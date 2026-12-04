// Bug-report relay for LoL Chat Translator (and any later app): receives a report from the app and emails it,
// with the zip attached, to the owner's verified inbox. The app holds no secrets; this Worker holds none either
// (sending to a verified destination address needs no key). See ../README.md for setup.
//
// POST /v1/report  JSON {app, version, ui_language?, message, contact?, attachment?: {filename, data(base64)}}
//   -> 200 {ok: true} | 4xx/5xx {ok: false, error}

const MAX_BODY = 8 * 1024 * 1024;          // bytes of JSON (a 5 MB zip is ~6.7 MB as base64)
const MAX_ZIP_B64 = 7 * 1024 * 1024;
const MAX_MESSAGE = 5000;                  // characters
const SAFE_NAME = /^[\w .()+-]{1,40}$/;     // app name / version
const ZIP_NAME = /^[\w.-]{1,120}\.zip$/;
const EMAIL = /^[^\s@<>()"',;:\\]{1,64}@[^\s@<>()"',;:\\]{1,190}\.[A-Za-z]{2,24}$/;

function reply(status, body) {
  return new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json" } });
}

// one line, printable, no header injection
function oneLine(s, max) {
  return String(s ?? "").replace(/[\r\n\t\u0000-\u001f\u007f]+/g, " ").trim().slice(0, max);
}

export function validate(body) {
  if (!body || typeof body !== "object") return "invalid JSON";
  const app = oneLine(body.app, 40), version = oneLine(body.version, 40);
  if (!SAFE_NAME.test(app) || !SAFE_NAME.test(version)) return "missing or invalid app/version";
  if (typeof body.message !== "string" || body.message.trim().length < 3) return "message too short";
  if (body.message.length > MAX_MESSAGE) return "message too long";
  if (body.contact && !EMAIL.test(oneLine(body.contact, 260))) return "invalid contact email";
  const a = body.attachment;
  if (a) {
    if (typeof a !== "object" || !ZIP_NAME.test(String(a.filename || ""))) return "invalid attachment name";
    if (typeof a.data !== "string" || a.data.length > MAX_ZIP_B64 || !/^[A-Za-z0-9+/]+={0,2}$/.test(a.data))
      return "invalid or too large attachment";
    if (!a.data.startsWith("UEsD")) return "attachment is not a zip";   // "PK\x03\x04" in base64
  }
  return null;
}

export function buildEmail(body, env, meta) {
  const app = oneLine(body.app, 40), version = oneLine(body.version, 40);
  const message = body.message.trim();
  const contact = body.contact ? oneLine(body.contact, 260) : "";
  const subject = `[${app} ${version}] Bug report: ${oneLine(message, 70)}`;
  const text = [
    `App: ${app} ${version}`,
    `App language: ${oneLine(body.ui_language, 10) || "?"}`,
    `Reply to: ${contact || "(no email given)"}`,
    `Country: ${meta.country || "?"}`,
    `Received: ${meta.time}`,
    "",
    "What went wrong:",
    message,
    "",
    body.attachment ? `Attached: ${body.attachment.filename}` : "No attachment (the user left the log out).",
  ].join("\n");
  const email = {
    from: { email: env.FROM, name: `${app} reports` },
    to: env.TO,
    subject,
    text,
  };
  if (contact) email.replyTo = contact;
  if (body.attachment) {
    email.attachments = [{ content: body.attachment.data, filename: body.attachment.filename,
                           type: "application/zip", disposition: "attachment" }];
  }
  return email;
}

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (request.method === "GET" && url.pathname === "/") return new Response("report relay ok\n");
    if (url.pathname !== "/v1/report") return reply(404, { ok: false, error: "not found" });
    if (request.method !== "POST") return reply(405, { ok: false, error: "use POST" });
    if (!env.TO || !env.FROM) return reply(500, { ok: false, error: "relay not configured" });

    const ip = request.headers.get("cf-connecting-ip") || "unknown";
    if (env.PER_IP && !(await env.PER_IP.limit({ key: ip })).success)
      return reply(429, { ok: false, error: "too many reports, try again in a minute" });
    if (env.ALL && !(await env.ALL.limit({ key: "all" })).success)
      return reply(429, { ok: false, error: "busy, try again in a minute" });

    const len = Number(request.headers.get("content-length") || 0);
    if (len > MAX_BODY) return reply(413, { ok: false, error: "report too large" });
    const raw = await request.text();
    if (raw.length > MAX_BODY) return reply(413, { ok: false, error: "report too large" });
    let body;
    try { body = JSON.parse(raw); } catch { return reply(400, { ok: false, error: "invalid JSON" }); }
    const bad = validate(body);
    if (bad) return reply(400, { ok: false, error: bad });

    const email = buildEmail(body, env, { country: request.cf?.country, time: new Date().toISOString() });
    try {
      await env.EMAIL.send(email);
    } catch (e) {
      console.error("send failed", e?.code, e?.message);
      return reply(502, { ok: false, error: "could not send the report", code: e?.code || null });
    }
    return reply(200, { ok: true });
  },
};
