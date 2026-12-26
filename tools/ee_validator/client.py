"""Small JSON-RPC client. Transport retries always reuse the original command ID."""
from __future__ import annotations

import http.client
import json
import threading
import time
import urllib.error
import urllib.request
from pathlib import Path


class ValidationFailure(RuntimeError):
    pass


class Client:
    def __init__(self, port: int = 15702, report: Path | None = None):
        self.url = f"http://127.0.0.1:{port}"
        self.port = port
        self.report = report
        self.session = 0
        self.process_id = None
        self.next_id = time.time_ns()
        self._heartbeat_stop = threading.Event()
        self._heartbeat_thread = None

    def rpc(self, method: str, params=None, timeout=5):
        body = json.dumps({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).encode()
        request = urllib.request.Request(self.url, body, {"Content-Type": "application/json"})
        try:
            with urllib.request.urlopen(request, timeout=timeout) as response:
                result = json.load(response)
        except http.client.IncompleteRead as error:
            # Let command retries and the heartbeat loop handle a lost response.
            raise OSError("Incomplete validator response") from error
        if "error" in result:
            raise ValidationFailure(str(result["error"]))
        return result["result"]

    def state(self):
        state = self.rpc("origins/validator/state")
        if self.process_id is None:
            self.process_id = state["process_id"]
        elif self.process_id != state["process_id"]:
            raise ValidationFailure("The BRP endpoint now belongs to a different game process")
        return state

    def receipt(self, command, *, session=None):
        return self.rpc("origins/validator/receipt", {"session": self.session if session is None else session, "id": command})

    def wait(self, predicate, *, seconds=30, allow_failure=False, realtime=False):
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
        requests = [{"session": self.session, "id": self.next_id + index, "action": step, "label": label}
                    for index, step in enumerate(actions)]
        self.next_id += len(requests)
        params = requests if batch else requests[0]
        for attempt in range(3):
            try:
                response = self.rpc("origins/validator/input_batch" if batch else "origins/validator/command", params)
                break
            except (OSError, urllib.error.URLError):
                if attempt == 2:
                    raise
        request, action = requests[-1], actions[-1]
        receipt = response[-1] if batch else response
        if self.report and batch:
            with (self.report / "commands.jsonl").open("a", encoding="utf-8") as log:
                for accepted in response[:-1]:
                    log.write(json.dumps(accepted) + "\n")
        if wait:
            def complete(state):
                nonlocal receipt
                receipt = self.receipt(request["id"], session=request["session"])
                if allow_rejection and receipt["phase"] == "rejected":
                    return True
                if receipt["phase"] in ("failed", "rejected", "cancelled"):
                    raise ValidationFailure(f"Command {request['id']}: {receipt['phase']}: {receipt.get('error')}")
                return receipt["phase"] == "executed"
            self.wait(complete, seconds=600 if action["op"] == "start" else 90, allow_failure=allow_failure, realtime=action["op"] in ("start", "pause", "resume", "step", "abort", "finish", "capture", "quit"))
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
