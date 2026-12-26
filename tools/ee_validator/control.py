"""Control the existing visible run without taking ownership or sending heartbeats."""
import argparse
import json
import time
from client import Client

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("action", choices=("pause", "resume", "step", "abort", "state", "quit"))
parser.add_argument("--port", type=int, default=15702)
args = parser.parse_args()
client = Client(args.port)
state = client.state()
if args.action == "state":
    print(json.dumps(state, indent=2))
else:
    client.session = state["session"]
    client.next_id = time.time_ns()
    # Quit closes the BRP endpoint before a subsequent receipt poll can complete.
    receipt = client.send({"op": args.action}, wait=args.action != "quit", allow_failure=True)
    print(json.dumps(receipt, indent=2))
