"""Stand-in of the management service for the update test on Windows.

It offers one signed release, writes down what the client sends and does not check the proof of the device:
the tests of the management service do that. It also writes down the server name of every connection, so that the test
can send the names of other services here and see whether somebody asks them.
"""

import argparse
import http.server
import json
import pathlib
import shutil
import ssl
import threading
from typing import Any

PORT = 443
PARTS = ("metadata", "targets")


class Service(http.server.ThreadingHTTPServer):
    def __init__(self, options: argparse.Namespace) -> None:
        super().__init__(("127.0.0.1", PORT), Handler)
        self.options = options
        self.has_result = False
        self.log_lock = threading.Lock()
        context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        context.load_cert_chain(options.certificate, options.key)
        context.sni_callback = lambda _socket, name, _context: self.record("server-name", {"name": name})
        self.socket = context.wrap_socket(self.socket, server_side=True)

    def record(self, purpose: str, body: dict[str, Any]) -> None:
        with self.log_lock, self.options.log.open("a", encoding="utf-8") as log:
            log.write(json.dumps({"purpose": purpose, "body": body}) + "\n")


class Handler(http.server.BaseHTTPRequestHandler):
    server: Service

    def do_POST(self) -> None:
        body = self.rfile.read(int(self.headers.get("Content-Length", 0)))
        purpose = self.path.removeprefix("/api/devices/")
        if purpose == "challenge":
            self.answer({"challenge": "test"})
        elif not self.path.startswith("/api/devices/update-"):
            self.send_error(404)
        elif not self.headers.get("X-ProteoDesk-Signature"):
            self.send_error(401)
        else:
            self.update(purpose, json.loads(body))

    def update(self, purpose: str, body: dict[str, Any]) -> None:
        options = self.server.options
        self.server.record(purpose, body)
        if purpose == "update-check":
            offer = {"updates": options.updates, "version": options.version, "file": options.package}
            self.answer({"updates": "none"} if self.server.has_result else offer)
        elif purpose == "update-file":
            self.send_file(body)
        else:
            self.server.has_result = True
            self.answer({})

    def send_file(self, wish: dict[str, Any]) -> None:
        folder = self.server.options.files / wish["part"]
        names = {file.name for file in folder.iterdir()} if wish["part"] in PARTS else set()
        if wish["name"] not in names:
            self.send_error(404)
            return
        file = folder / wish["name"]
        self.send_response(200)
        self.send_header("Content-Length", str(file.stat().st_size))
        self.end_headers()
        with file.open("rb") as content:
            shutil.copyfileobj(content, self.wfile)

    def answer(self, value: dict[str, Any]) -> None:
        content = json.dumps(value).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(content)))
        self.end_headers()
        self.wfile.write(content)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("files", "log", "certificate", "key"):
        parser.add_argument(f"--{name}", type=pathlib.Path, required=True)
    for name in ("version", "package"):
        parser.add_argument(f"--{name}", required=True)
    parser.add_argument("--updates", choices=("available", "disabled"), required=True)
    Service(parser.parse_args()).serve_forever()


if __name__ == "__main__":
    main()
