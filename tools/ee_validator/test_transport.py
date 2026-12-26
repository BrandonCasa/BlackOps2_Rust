import http.client
import io
import json
import unittest
from unittest.mock import patch

from client import Client, ValidationFailure


class Transport(unittest.TestCase):
    def test_truncated_reply_retries_the_same_command(self):
        client = Client()
        with patch("client.urllib.request.urlopen", side_effect=[
            http.client.IncompleteRead(b'{"result":', 18),
            io.BytesIO(b'{"result":{"phase":"accepted"}}'),
        ]) as send:
            receipt = client.send({"op": "pause"}, wait=False)
        self.assertEqual(receipt["phase"], "accepted")
        first, retry = [json.loads(call.args[0].data) for call in send.call_args_list]
        self.assertEqual(first, retry)
        self.assertEqual(first["params"]["id"], client.next_id - 1)

    def test_command_rejections_are_not_retried(self):
        with patch("client.urllib.request.urlopen", return_value=io.BytesIO(b'{"error":"rejected"}')) as send:
            with self.assertRaises(ValidationFailure):
                Client().send({"op": "pause"}, wait=False)
        send.assert_called_once()
