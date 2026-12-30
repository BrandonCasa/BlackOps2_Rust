import http.client
import io
import json
import unittest
import urllib.error
from unittest.mock import patch

from client import Client, ValidationFailure


def reply(result):
    return io.BytesIO(json.dumps({"id": 1, "result": result}).encode())


class Transport(unittest.TestCase):
    def test_batch_observations_check_process_order_length_and_session(self):
        client = Client()
        state = dict(session=0, process_id=123, receipt_batches=True)
        rows = [dict(request=dict(session=0, id=i), phase="executed") for i in (40, 41)]
        with patch.object(client, "rpc", side_effect=[state, rows, rows[::-1], rows[:1], rows]) as rpc:
            client.state()
            self.assertEqual(client.receipts(40, 2), rows)
            rpc.assert_called_with("origins/validator/receipt", dict(
                session=0, id=40, count=2, process_id=123))
            for _ in range(2):
                with self.assertRaises(ValidationFailure):
                    client.receipts(40, 2)
            client.session = 1
            with self.assertRaises(ValidationFailure):
                client.receipts(40, 2)
            self.assertEqual(client.receipts(40, 0), [])
            for n in [-1, 65, 1.0, True]:
                with self.assertRaises(ValidationFailure):
                    client.receipts(40, n)
            self.assertEqual(rpc.call_count, 5)

    def test_older_process_can_still_report_separate_fixed_tick_observations(self):
        client = Client()
        rows = [dict(request=dict(session=0, id=i), phase="executed") for i in (7, 8)]
        with patch.object(client, "rpc", side_effect=rows) as rpc:
            self.assertEqual(client.receipts(7, 2), rows)
            self.assertEqual(rpc.call_count, 2)

    def test_lost_state_and_receipt_do_not_reissue_input(self):
        client = Client()
        client.process_id = 123
        client.next_id = 42
        command = {"session": 0, "id": 42}
        state = {"process_id": 123, "session": 0,
                 "control": {"failure": None, "aborted": False, "simulation_seconds": 0}}

        with patch("client.urllib.request.urlopen", side_effect=[
            reply({"phase": "accepted", "request": command}),
            ConnectionResetError("connection reset"), reply(state),
            http.client.IncompleteRead(b"{", 15), reply({"phase": "executed", "request": command}),
        ]) as send:
            receipt = client.input()
        self.assertEqual(receipt["phase"], "executed")
        calls = [json.loads(call.args[0].data) for call in send.call_args_list]
        self.assertEqual([call["method"].split("/")[-1] for call in calls],
                         ["command", "state", "state", "receipt", "receipt"])
        self.assertEqual(calls[0]["params"]["process_id"], 123)
        self.assertEqual(calls[-1]["params"], command)

    def test_slow_capture_recovers_from_two_timeouts_without_resending_the_capture(self):
        class SlowBody(io.BytesIO):
            def read(self):
                raise TimeoutError("timed out")

        client = Client()
        client.process_id, client.session, client.next_id = 123, 1, 42
        command = {"session": 1, "id": 42}
        state = {"process_id": 123, "session": 1,
                 "control": {"failure": None, "aborted": False, "simulation_seconds": 291}}
        with patch("client.urllib.request.urlopen", side_effect=[
            reply({"phase": "accepted", "request": command}),
            SlowBody(), urllib.error.URLError(TimeoutError()), reply(state),
            TimeoutError(), reply({"phase": "executed", "request": command, "after": {"width": 1920}}),
        ]) as send:
            receipt = client.send({"op": "capture", "name": "high_maintenance_symbols"})
        calls = [json.loads(call.args[0].data) for call in send.call_args_list]
        self.assertEqual([call["method"].split("/")[-1] for call in calls],
                         ["command", "state", "state", "state", "receipt", "receipt"])
        self.assertEqual(calls[-1]["params"], command)
        self.assertEqual(calls[-2], calls[-1])
        self.assertEqual(receipt["after"]["width"], 1920)
        self.assertEqual(client.next_id, 43)

    def test_repeated_timeouts_are_bounded_and_identify_the_method(self):
        for method, attempts in (("state", 3), ("receipt", 3), ("command", 1),
                                 ("input_batch", 1), ("heartbeat", 1)):
            method = f"origins/validator/{method}"
            with self.subTest(method=method), patch("client.urllib.request.urlopen", side_effect=TimeoutError()) as send:
                with self.assertRaisesRegex(TimeoutError, method):
                    Client().rpc(method, timeout=2)
                self.assertEqual(send.call_count, attempts)
                self.assertTrue(all(call.kwargs["timeout"] == 2 for call in send.call_args_list))
        with patch("client.urllib.request.urlopen", side_effect=urllib.error.URLError(ConnectionRefusedError())) as send:
            with self.assertRaises(urllib.error.URLError):
                Client().state()
            send.assert_called_once()

    def test_timed_out_reads_still_check_process_and_original_session(self):
        for pid, session, error in ((456, 1, "different game process"), (123, 2, "session changed"),
                                    (123, True, "invalid game session")):
            client = Client()
            client.process_id, client.session, client.next_id = 123, 1, 42
            state = {"process_id": pid, "session": session,
                     "control": {"failure": None, "aborted": False, "simulation_seconds": 291}}
            with self.subTest(pid=pid, session=session), patch("client.urllib.request.urlopen", side_effect=[
                reply({"phase": "accepted", "request": {"session": 1, "id": 42}}),
                TimeoutError(), reply(state),
            ]) as send, self.assertRaisesRegex(ValidationFailure, error):
                client.input()
            self.assertEqual(send.call_count, 3)
            self.assertEqual((client.process_id, client.session, client.next_id), (123, 1, 43))
        for session, command in ((2, 42), (1, 43), (True, 42)):
            with self.subTest(session=session, command=command), patch("client.urllib.request.urlopen", side_effect=[
                TimeoutError(), reply({"phase": "executed", "request": {"session": session, "id": command}}),
            ]), self.assertRaisesRegex(ValidationFailure, "Unexpected receipt"):
                Client().receipt(42, session=1)

    def test_start_receipt_remains_in_the_requesting_session_after_a_timeout(self):
        client = Client()
        client.process_id, client.session, client.next_id = 123, 1, 42
        command = {"session": 1, "id": 42}
        state = {"process_id": 123, "session": 2, "control": {"failure": None, "aborted": False}}
        with patch("client.urllib.request.urlopen", side_effect=[
            reply({"phase": "accepted", "request": command}), TimeoutError(), reply(state),
            reply({"phase": "executed", "request": command, "resulting_session": 2}),
        ]) as send:
            receipt = client.send({"op": "start"})
        self.assertEqual(receipt["resulting_session"], 2)
        self.assertEqual(json.loads(send.call_args.args[0].data)["params"], command)

    def test_ambiguous_mutation_timeout_reuses_one_id_and_stops(self):
        client = Client()
        client.process_id, client.session, client.next_id = 123, 1, 42
        with patch("client.urllib.request.urlopen", side_effect=TimeoutError()) as send:
            with self.assertRaisesRegex(TimeoutError, "origins/validator/command"):
                client.send({"op": "input", "ticks": 1, "held": ["fire"]})
        self.assertEqual(send.call_count, 3)
        self.assertEqual(len({call.args[0].data for call in send.call_args_list}), 1)
        self.assertEqual(json.loads(send.call_args.args[0].data)["params"]["id"], 42)
        self.assertEqual(client.next_id, 43)

    def test_incomplete_reads_stop_after_one_retry_and_recheck_ownership(self):
        client = Client()
        client.process_id = 123
        with patch("client.urllib.request.urlopen", side_effect=ConnectionResetError) as send:
            with self.assertRaises(OSError):
                client.state()
        self.assertEqual(send.call_count, 2)
        with patch("client.urllib.request.urlopen", side_effect=[
            io.BytesIO(b'{"id":'), io.BytesIO(b'{"id":1,"result":{"process_id":321}}'),
        ]):
            with self.assertRaisesRegex(ValidationFailure, "different game process"):
                client.state()
        self.assertEqual(client.process_id, 123)

    def test_missing_process_id_never_opens_an_unowned_session(self):
        for state in (None, {}, {"process_id": None}, {"process_id": True}, {"process_id": 0}):
            with self.subTest(state=state), patch.object(Client, "rpc", return_value=state):
                with self.assertRaisesRegex(ValidationFailure, "process ID"):
                    Client().state()

    def test_truncated_reply_retries_the_same_command(self):
        client = Client()
        client.next_id = 43
        with patch("client.urllib.request.urlopen", side_effect=[
            http.client.IncompleteRead(b'{"result":', 18),
            io.BytesIO(b'{"id":1,"result":{"phase":"accepted","request":{"session":0,"id":43}}}'),
        ]) as send:
            receipt = client.send({"op": "pause"}, wait=False)
        self.assertEqual(receipt["phase"], "accepted")
        first, retry = [json.loads(call.args[0].data) for call in send.call_args_list]
        self.assertEqual(first, retry)
        self.assertEqual(first["params"]["id"], client.next_id - 1)

    def test_command_rejections_are_not_retried(self):
        with patch("client.urllib.request.urlopen", return_value=io.BytesIO(b'{"id":1,"error":"rejected"}')) as send:
            with self.assertRaises(ValidationFailure):
                Client().send({"op": "pause"}, wait=False)
        send.assert_called_once()

    def test_bad_json_retries_preserve_the_entire_batch(self):
        client = Client()
        client.process_id = 123
        actions = [{"op": "input", "ticks": n} for n in (1, 2)]
        calls = []

        def reply(request, timeout):
            calls.append(json.loads(request.data))
            if len(calls) == 1:
                return io.BytesIO(b'{"result":[')
            receipts = [{"request": r, "phase": "accepted"} for r in calls[-1]["params"]]
            return io.BytesIO(json.dumps({"id": 1, "result": receipts}).encode())

        with patch("client.urllib.request.urlopen", side_effect=reply):
            receipt = client.send(actions, wait=False)
        self.assertEqual(len(calls), 2)
        self.assertEqual(calls[0], calls[1])
        self.assertEqual([r["process_id"] for r in calls[0]["params"]], [123, 123])
        self.assertEqual(receipt["request"]["id"], client.next_id - 1)

    def test_mismatched_transport_and_batch_receipts_are_never_accepted(self):
        client = Client()
        with patch("client.urllib.request.urlopen", return_value=io.BytesIO(b'{"id":2,"result":{}}')):
            with self.assertRaises(ValidationFailure):
                client.state()
        for reply in ([], [{"phase": "accepted"}], [{"phase": "executed"}] * 3, [
                {"request": {"id": 2, "session": 0}, "phase": "accepted"},
                {"request": {"id": 1, "session": 0}, "phase": "accepted"}]):
            with self.subTest(reply=reply), patch.object(client, "rpc", return_value=reply):
                client.next_id = 1
                with self.assertRaises(ValidationFailure):
                    client.send([{"op": "input", "ticks": 1}] * 2, wait=False)

    def test_invalid_batch_lengths_do_not_consume_ids_or_contact_the_game(self):
        client = Client()
        first = client.next_id
        with patch.object(client, "rpc") as rpc:
            for n in (0, 65):
                with self.subTest(n=n), self.assertRaises(ValidationFailure):
                    client.send([{"op": "input", "ticks": 1}] * n, wait=False)
            rpc.assert_not_called()
        self.assertEqual(client.next_id, first)

    def test_receipt_poll_checks_session_id_and_phase(self):
        client = Client()
        for session, command, phase in [(2, 1, "executed"), (1, 2, "executed"), (1, 1, "unknown")]:
            receipt = {"request": {"session": session, "id": command}, "phase": phase}
            with self.subTest(receipt=receipt), patch.object(client, "rpc", return_value=receipt):
                with self.assertRaises(ValidationFailure):
                    client.receipt(1, session=1)

    def test_invalid_deadlines_are_rejected_without_polling(self):
        client = Client()
        with patch.object(client, "state") as poll:
            for seconds in [0, -1, float("inf"), float("nan")]:
                with self.subTest(seconds=seconds), self.assertRaises(ValidationFailure):
                    client.wait(lambda _: False, seconds=seconds)
            poll.assert_not_called()
