// Local traffic for the connections-page benchmark state.
//
// The 3000-node profile points every node at an HTTP proxy on 127.0.0.1:20000.
// This script serves that proxy and a small streaming target on 127.0.0.1:18080,
// then opens continuous HTTP requests through mihomo's mixed port (7897) so the
// selected node carries steady download traffic and the core keeps live connections.
import http from "node:http";
import net from "node:net";

const PROXY_PORT = 20000;
const TARGET_PORT = 18080;
const MIXED_PORT = Number(process.env.BENCH_MIXED_PORT ?? "7897");
const sockets = new Set();

const target = http.createServer((req, res) => {
  res.writeHead(200, { "content-type": "application/octet-stream", "cache-control": "no-store" });
  const chunk = Buffer.alloc(16 * 1024, 0x61);
  const timer = setInterval(() => {
    if (res.destroyed || res.writableEnded) {
      clearInterval(timer);
      return;
    }
    res.write(chunk);
  }, 100);
  req.on("close", () => clearInterval(timer));
});

const proxy = http.createServer((req, res) => {
  let destination;
  try {
    destination = new URL(req.url);
  } catch {
    res.writeHead(400);
    res.end();
    return;
  }
  const upstream = http.request(
    {
      host: destination.hostname,
      port: Number(destination.port || 80),
      path: `${destination.pathname}${destination.search}`,
      method: req.method,
      headers: { ...req.headers, host: destination.host },
    },
    (response) => {
      res.writeHead(response.statusCode ?? 502, response.headers);
      response.pipe(res);
    },
  );
  upstream.on("error", () => {
    if (!res.headersSent) res.writeHead(502);
    res.end();
  });
  req.on("close", () => upstream.destroy());
  req.pipe(upstream);
});

// mihomo's HTTP outbound tunnels TCP through CONNECT on the upstream proxy.
proxy.on("connect", (req, clientSocket, head) => {
  const match = /^(.+):(\d+)$/.exec(req.url ?? "");
  if (!match) {
    clientSocket.destroy();
    return;
  }
  const upstream = net.connect(Number(match[2]), match[1], () => {
    clientSocket.write("HTTP/1.1 200 Connection Established\r\n\r\n");
    if (head && head.length > 0) upstream.write(head);
    upstream.pipe(clientSocket);
    clientSocket.pipe(upstream);
  });
  upstream.on("error", () => clientSocket.destroy());
  clientSocket.on("error", () => upstream.destroy());
  sockets.add(upstream);
  upstream.on("close", () => sockets.delete(upstream));
});

for (const server of [target, proxy]) {
  server.on("connection", (socket) => {
    sockets.add(socket);
    socket.on("close", () => sockets.delete(socket));
  });
}

let active = 0;
function openStream() {
  if (active >= 3) return;
  active += 1;
  const req = http.request(
    {
      host: "127.0.0.1",
      port: MIXED_PORT,
      method: "GET",
      path: `http://127.0.0.1:${TARGET_PORT}/stream`,
      headers: { host: `127.0.0.1:${TARGET_PORT}`, connection: "close" },
    },
    (response) => {
      response.on("data", () => {});
      response.on("end", () => {
        active -= 1;
      });
      response.on("error", () => {
        active -= 1;
      });
    },
  );
  req.on("error", () => {
    active -= 1;
  });
  req.end();
}

target.listen(TARGET_PORT, "127.0.0.1", () => {
  proxy.listen(PROXY_PORT, "127.0.0.1", () => {
    console.log("traffic ready");
    setInterval(openStream, 200);
    openStream();
  });
});

const shutdown = () => {
  for (const socket of sockets) socket.destroy();
  target.close();
  proxy.close();
  process.exit(0);
};
process.on("SIGTERM", shutdown);
process.on("SIGINT", shutdown);
