"""Small JSON-RPC client. Transport retries always reuse the original command ID."""
from __future__ import annotations

import http.client
import json
import math
import threading
import time
import urllib.error
import urllib.request
from pathlib import Path

GAMEPLAY_SPEEDS = range(1, 51)


class ValidationFailure(RuntimeError):
    pass


def check_receipt(receipt, request):
    actual = receipt.get("request") if isinstance(receipt, dict) else None
    if not isinstance(actual, dict) or any(type(actual.get(k)) is not int or actual[k] != request[k]
                                           for k in ("session", "id")):
        raise ValidationFailure(f"Unexpected receipt for command {request['id']}")
    if receipt.get("phase") not in ("accepted", "executed", "rejected", "failed", "cancelled"):
        raise ValidationFailure(f"Invalid phase for command {request['id']}")
    return receipt


class Client:
    def __init__(self, port: int = 15702, report: Path | None = None):
        self.url = f"http://127.0.0.1:{port}"
        self.port = port
        self.report = report
        self.session = 0
        self.process_id = None
        self.receipt_batches = False
        self.next_id = time.time_ns()
        self._heartbeat_stop = threading.Event()
        self._heartbeat_thread = None

    def rpc(self, method: str, params=None, timeout=5):
        body = json.dumps({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).encode()
        request = urllib.request.Request(self.url, body, {"Content-Type": "application/json"})
        # A busy frame can outlast two read timeouts. Only retry observations
        # here. Commands have their own same-ID retries in send().
        read = method in ("origins/validator/state", "origins/validator/receipt")
        attempts = 3 if read else 1
        for attempt in range(1, attempts + 1):
            try:
                with urllib.request.urlopen(request, timeout=timeout) as response:
                    result = json.load(response)
                break
            except (TimeoutError, urllib.error.URLError) as error:
                # urllib wraps connect timeouts but body reads can raise directly.
                if isinstance(error, urllib.error.URLError) and not isinstance(error.reason, TimeoutError):
                    raise
                if attempt == attempts:
                    raise TimeoutError(f"Timed out reading {method} ({timeout}s per request)") from error
            except (http.client.IncompleteRead, json.JSONDecodeError, UnicodeDecodeError,
                    ConnectionResetError, ConnectionAbortedError) as error:
                if not read or attempt >= 2:
                    raise OSError(f"Incomplete validator response to {method}: {error}") from error
        if not isinstance(result, dict) or result.get("id") != 1:
            raise ValidationFailure(f"Unexpected validator reply to {method}")
        if "error" in result:
            raise ValidationFailure(str(result["error"]))
        if "result" not in result:
            raise ValidationFailure(f"Missing validator result for {method}")
        return result["result"]

    def state(self):
        state = self.rpc("origins/validator/state")
        pid = state.get("process_id") if isinstance(state, dict) else None
        if type(pid) is not int or pid <= 0:
            raise ValidationFailure("Missing or invalid game process ID")
        if self.process_id is not None and self.process_id != pid:
            raise ValidationFailure("The BRP endpoint now belongs to a different game process")
        if type(state.get("session")) is not int or state["session"] < 0:
            raise ValidationFailure("Missing or invalid game session")
        self.process_id = pid
        self.receipt_batches = state.get("receipt_batches") is True
        return state

    def receipt(self, command, *, session=None):
        key = {"session": self.session if session is None else session, "id": command}
        return check_receipt(self.rpc("origins/validator/receipt", key), key)

    def receipts(self, first, count):
        """Read one input sequence in a single frame, checking every identity."""
        if type(count) is not int or not 0 <= count <= 64:
            raise ValidationFailure("Expected up to 64 receipts")
        if not count:
            return []
        session = self.session
        if not self.receipt_batches:
            return [self.receipt(first + i, session=session) for i in range(count)]
        rows = self.rpc("origins/validator/receipt", dict(
            session=session, id=first, count=count, process_id=self.process_id))
        if not isinstance(rows, list) or len(rows) != count:
            raise ValidationFailure(f"Expected {count} command receipts")
        return [check_receipt(row, dict(session=session, id=first + i))
                for i, row in enumerate(rows)]

    def wait(self, predicate, *, seconds=30, allow_failure=False, realtime=False):
        if not math.isfinite(seconds) or seconds <= 0:
            raise ValidationFailure("Wait duration must be finite and positive")
        remaining = seconds
        previous = time.monotonic()
        last_progress = previous
        previous_sim = None
        previous_session = None
        last = None
        while remaining > 0:
            last = self.state()
            now = time.monotonic()
            if realtime:
                remaining -= now - previous
            else:
                simulation = last["control"]["simulation_seconds"]
                if previous_session == last["session"] and previous_sim is not None:
                    if simulation > previous_sim:
                        last_progress = now
                        remaining -= simulation - previous_sim
                previous_sim, previous_session = simulation, last["session"]
            previous = now
            if not allow_failure and (last["control"]["failure"] or last["control"]["aborted"]):
                raise ValidationFailure(last["control"]["failure"] or "Run aborted")
            if predicate(last):
                return last
            if not realtime and now - last_progress >= 60:
                raise ValidationFailure(f"Simulation stalled for 60s at tick {last['control']['tick']}")
            time.sleep(0.015)
        control = last["control"]
        feet = (last.get("player") or {}).get("feet")
        raise ValidationFailure(f"Wait timed out after {seconds}s at tick {control['tick']}, feet {feet}; {control.get('label', '')[:160]}")

    def send(self, action, *, label="", wait=True, allow_failure=False, allow_rejection=False):
        batch = isinstance(action, list)
        actions = action if batch else [action]
        if not 1 <= len(actions) <= 64:
            raise ValidationFailure("Input batch must contain 1..64 commands")
        for step in actions:
            if step.get("op") == "input" and type(step.get("ticks")) is not int:
                raise ValidationFailure("Input ticks must be an integer")
        session = self.session
        requests = [{"session": session, "id": self.next_id + index, "action": step, "label": label}
                    for index, step in enumerate(actions)]
        if self.process_id is not None:
            for request in requests:
                request["process_id"] = self.process_id
        self.next_id += len(requests)
        params = requests if batch else requests[0]
        for attempt in range(3):
            try:
                response = self.rpc("origins/validator/input_batch" if batch else "origins/validator/command", params)
                break
            except OSError:
                if attempt == 2:
                    raise
        receipts = response if batch else [response]
        if not isinstance(receipts, list) or len(receipts) != len(requests):
            raise ValidationFailure(f"Expected {len(requests)} command receipts")
        for receipt, request in zip(receipts, requests, strict=True):
            check_receipt(receipt, request)
        request, action, receipt = requests[-1], actions[-1], receipts[-1]
        if self.report and batch:
            with (self.report / "commands.jsonl").open("a", encoding="utf-8") as log:
                for accepted in receipts[:-1]:
                    log.write(json.dumps(accepted) + "\n")
        if wait:
            def complete(state):
                nonlocal receipt
                if action["op"] != "start" and state["session"] != request["session"]:
                    raise ValidationFailure(f"Game session changed while waiting for command {request['id']}")
                receipt = self.receipt(request["id"], session=request["session"])
                if allow_rejection and receipt["phase"] == "rejected":
                    return True
                if receipt["phase"] in ("failed", "rejected", "cancelled"):
                    raise ValidationFailure(f"Command {request['id']}: {receipt['phase']}: {receipt.get('error')}")
                return receipt["phase"] == "executed"
            self.wait(complete, seconds=600 if action["op"] == "start" else 90, allow_failure=allow_failure,
                      realtime=action["op"] in ("start", "pause", "resume", "step", "abort", "finish",
                                                "capture", "render_feature", "quit"))
        if self.report:
            with (self.report / "commands.jsonl").open("a", encoding="utf-8") as log:
                log.write(json.dumps(receipt) + "\n")
        return receipt

    def input(self, ticks=1, held=(), *, aim=None, aim_entity=None, look=(0, 0), label=""):
        return self.send({"op": "input", "ticks": ticks, "held": list(held), "aim": aim,
                          "aim_entity": aim_entity, "look": list(look)}, label=label)

    def beat_start(self):
        self.beat_stop()
        self._heartbeat_stop.clear()
        def heartbeat():
            while not self._heartbeat_stop.is_set():
                try:
                    if self.process_id is None:
                        self.state()
                    self.rpc("origins/validator/heartbeat", {"session": self.session,
                                                            "process_id": self.process_id}, timeout=1)
                except ValidationFailure:
                    try:
                        self.session = self.state()["session"]
                    except (OSError, ValidationFailure):
                        pass
                except OSError:
                    pass
                self._heartbeat_stop.wait(0.5)
        self._heartbeat_thread = threading.Thread(target=heartbeat, daemon=True)
        self._heartbeat_thread.start()

    def beat_stop(self):
        self._heartbeat_stop.set()
        if self._heartbeat_thread:
            self._heartbeat_thread.join(timeout=6)
            self._heartbeat_thread = None
