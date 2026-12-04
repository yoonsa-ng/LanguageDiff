// Local test of the relay with Cloudflare's bindings simulated:  node report_relay/test.mjs
import worker from "./src/index.js";
import assert from "node:assert/strict";

const sent = [];
let allow = true;
const env = {
  FROM: "reports@example.com", TO: "owner@example.com",
  EMAIL: { send: async (m) => { if (m.subject.includes("FAILSEND")) { const e = new Error("x"); e.code = "E_DELIVERY_FAILED"; throw e; } sent.push(m); return { messageId: "1" }; } },
  PER_IP: { limit: async () => ({ success: allow }) },
  ALL: { limit: async () => ({ success: true }) },
};
const zip = Buffer.from("PK\x03\x04 fake zip").toString("base64");
const post = (body, path = "/v1/report") => worker.fetch(new Request("https://r.example.com" + path, {
  method: "POST", body: typeof body === "string" ? body : JSON.stringify(body), headers: { "cf-connecting-ip": "1.2.3.4" } }), env);
const good = { app: "LoL Chat Translator", version: "1.0.0", ui_language: "ko", message: "overlay vanished\nafter alt-tab",
               contact: "player@example.com", attachment: { filename: "LoLChatTranslator-1.0.0-report-1.zip", data: zip } };

let r = await post(good);
assert.equal(r.status, 200, await r.clone().text());
const m = sent.at(-1);
assert.equal(m.to, "owner@example.com");
assert.equal(m.replyTo, "player@example.com");
assert.equal(m.subject, "[LoL Chat Translator 1.0.0] Bug report: overlay vanished after alt-tab");
assert.equal(m.attachments[0].type, "application/zip");
assert.match(m.text, /App language: ko/);

r = await post({ ...good, contact: undefined, attachment: undefined });
assert.equal(r.status, 200); assert.equal(sent.at(-1).replyTo, undefined); assert.equal(sent.at(-1).attachments, undefined);

const bad = [
  [{ ...good, message: "" }, "message too short"],
  [{ ...good, app: "x\r\nBcc: victim@example.com" }, "missing or invalid app/version"],
  [{ ...good, contact: "a@b.com\r\nBcc: v@x.com" }, "invalid contact email"],
  [{ ...good, attachment: { filename: "evil.exe", data: zip } }, "invalid attachment name"],
  [{ ...good, attachment: { filename: "a.zip", data: Buffer.from("MZ").toString("base64") } }, "attachment is not a zip"],
  [{ ...good, message: "x".repeat(6000) }, "message too long"],
  ["not json", "invalid JSON"],
];
for (const [body, err] of bad) {
  r = await post(body);
  assert.equal(r.status, 400); assert.equal((await r.json()).error, err);
}
r = await post({ ...good, message: "FAILSEND please" });
assert.equal(r.status, 502);
assert.equal((await post(good, "/other")).status, 404);
assert.equal((await worker.fetch(new Request("https://r.example.com/v1/report"), env)).status, 405);
allow = false;
assert.equal((await post(good)).status, 429);
console.log(`all relay tests passed (${sent.length} emails built)`);
