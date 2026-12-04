// Runs the relay locally on http://127.0.0.1:8787 with email sending simulated (prints what would be sent).
//   node report_relay/dev_server.mjs
import http from "node:http";
import worker from "./src/index.js";
const env = {
  FROM: "reports@example.com", TO: "owner@example.com",
  EMAIL: { send: async (m) => { console.log(JSON.stringify({ to: m.to, replyTo: m.replyTo, subject: m.subject, text: m.text,
    attachment: m.attachments?.[0] && { filename: m.attachments[0].filename, base64_chars: m.attachments[0].content.length } })); return { messageId: "local" }; } },
};
http.createServer(async (req, res) => {
  const chunks = []; for await (const c of req) chunks.push(c);
  const r = await worker.fetch(new Request("http://127.0.0.1:8787" + req.url, { method: req.method,
    headers: req.headers, body: req.method === "POST" ? Buffer.concat(chunks) : undefined }), env);
  res.writeHead(r.status, Object.fromEntries(r.headers)); res.end(await r.text());
}).listen(8787, "127.0.0.1", () => console.log("relay on http://127.0.0.1:8787"));
