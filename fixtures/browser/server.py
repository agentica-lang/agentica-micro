"""server.py FOLDER: serves it to this machine, and says at which port. An answer
to `wait?PAGE` comes after somebody has asked for `over?PAGE`."""

import sys
from collections import defaultdict
from functools import partial
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from threading import Event

over: defaultdict[str, Event] = defaultdict(Event)


class Handler(SimpleHTTPRequestHandler):
    def do_GET(self) -> None:
        call, _, page = self.path.partition("?")
        if call == "/over":
            over[page].set()
        elif call == "/wait":
            over[page].wait()
            del over[page]
        else:
            try:
                return super().do_GET()
            except ConnectionError:
                return  # The page did not want the rest.
        self.send_response(204)
        self.end_headers()

    def log_message(self, *_: object) -> None:
        pass


server = ThreadingHTTPServer(("127.0.0.1", 0), partial(Handler, directory=sys.argv[1]))
print(server.server_port, flush=True)
server.serve_forever()
