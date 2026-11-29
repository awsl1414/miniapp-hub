import http.client
import http.server
import re
import ssl
import sys

origin_port, expected_host, cert, key = sys.argv[1:]
path_rule = re.compile(r"/internal/wechat-media-review/[A-Za-z0-9_-]{21}[AQgw]\Z")


class Gateway(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    raw_requestline: bytes

    def log_message(self, format, *args):
        pass

    def log_request(self, code="-", size="-"):
        print(f"wechat_media_review status={code}", flush=True)

    def send_error(self, code, message=None, explain=None):
        self.respond(code)

    def respond(self, code, body=b"", headers=()):
        self.close_connection = True
        self.send_response(code)
        self.send_header("Connection", "close")
        self.send_header("Cache-Control", "private, no-store")
        self.send_header("Content-Length", str(len(body)))
        for name, value in headers:
            self.send_header(name, value)
        self.end_headers()
        if body and self.command != "HEAD":
            self.wfile.write(body)

    def serve_review(self):
        target = self.raw_requestline.split(b" ")[1:2]
        if (self.headers.get_all("Host") != [expected_host]
                or target != [self.path.encode("latin-1")]
                or not path_rule.fullmatch(self.path)):
            return self.respond(404)
        if self.command != "GET":
            return self.respond(405, headers=[("Allow", "GET")])
        if (self.headers.get_all("Transfer-Encoding") or self.headers.get_all("Content-Encoding")
                or self.headers.get_all("Content-Length") not in (None, ["0"])):
            return self.respond(404)
        upstream = http.client.HTTPConnection("127.0.0.1", int(origin_port), timeout=3)
        try:
            headers = {"Range": self.headers["Range"]} if "Range" in self.headers else {}
            upstream.request("GET", self.path, headers=headers)
            reply = upstream.getresponse()
            body = reply.read(5 * 1024 * 1024 + 1)
            if len(body) > 5 * 1024 * 1024 or reply.status not in (200, 404, 416, 503):
                return self.respond(503)
            headers = [(key, value) for key, value in reply.getheaders()
                       if key.lower() in ("content-type", "x-content-type-options") and reply.status == 200]
            return self.respond(reply.status, body if reply.status == 200 else b"", headers)
        except (OSError, http.client.HTTPException):
            return self.respond(503)
        finally:
            upstream.close()

    do_GET = do_HEAD = do_POST = do_OPTIONS = do_PUT = do_DELETE = do_PATCH = serve_review


class Server(http.server.ThreadingHTTPServer):
    def handle_error(self, request, client_address):
        print("wechat_media_review transport_error", flush=True)


with Server(("127.0.0.1", 0), Gateway) as server:
    # 本机夹具先绑定随机端口，Host 必须匹配对外宣布的地址。
    expected_host += f":{server.server_port}"
    tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    tls.minimum_version = ssl.TLSVersion.TLSv1_2
    tls.load_cert_chain(cert, key)
    server.socket = tls.wrap_socket(server.socket, server_side=True)
    print(server.server_port, flush=True)
    server.serve_forever()
