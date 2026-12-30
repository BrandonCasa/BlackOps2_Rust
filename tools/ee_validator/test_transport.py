import http.client
import io
import json
import unittest
from unittest.mock import patch

from client import Client, ValidationFailure


class Transport(unittest.TestCase):
    def test_lost_state_and_receipt_do_not_reissue_input(self):
        client = Client()
        client.process_id = 123
        client.next_id = 42
        command = {"session": 0, "id": 42}
        state = {"process_id": 123, "session": 0,
                 "control": {"failure": None, "aborted": False, "simulation_seconds": 0}}

        def reply(result):
            return io.BytesIO(json.dumps({"id": 1, "result": result}).encode())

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
