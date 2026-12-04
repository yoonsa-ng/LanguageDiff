# Report relay (Cloudflare Worker)

The app's **Report a problem → Send** posts the report to `https://report.yoonsa.ng/v1/report`. This Worker
checks it and emails it to your own inbox with the zip attached. It is free on Cloudflare's free plan
(sending to your own verified address costs nothing).

* yoonsa.ng's own email stays on **Proton Mail**: nothing changes on the main domain. The Worker sends from
  `reports@relay.yoonsa.ng` (a subdomain onboarded to Cloudflare Email **Sending**, whose records live under
  `cf-bounce.relay.yoonsa.ng`) to `bugreport@yoonsa.ng`, which Proton receives like any other email.
* No secrets anywhere: sending to a verified destination address needs no key.
* Abuse limits: 3 reports a minute per sender, 20 a minute in total, 8 MB per report, zip attachments only,
  checked fields (no header tricks).
* Subject: `[LoL Chat Translator 1.0.0] Bug report: <first words>`; Reply-To is the user's email if they gave one.

## One-time setup (about 10 minutes)

Do **not** onboard yoonsa.ng itself to Email *Routing*: it would replace Proton's MX records and stop your email.

**0. In Proton:** make sure `bugreport@yoonsa.ng` receives mail (an address or alias on your custom domain, or a
catch-all). Send it a test email from anywhere if unsure.

**1. Verify the Proton address in Cloudflare**

dash.cloudflare.com → your account → **Email Routing** page → **Destination addresses** (top right) → **Add** →
`bugreport@yoonsa.ng`. Open the email Cloudflare sends to Proton and click **Verify email address**.

**2. Onboard the sending subdomain**

Account → **Email Service** → **Email Sending** → **Onboard Domain** → enter `relay.yoonsa.ng` → let it add its
records (they are all under `relay.yoonsa.ng`) → **Done**. Wait until it shows as verified/active.

**3. Deploy the Worker** (PowerShell, in this folder)

```powershell
cd "F:\Claude Code\lolchat\report_relay"
```

```powershell
npx wrangler login
```

A browser page opens: sign in to Cloudflare and click **Allow**. Then:

```powershell
npx wrangler deploy
```

`deploy` also creates `report.yoonsa.ng` (a Worker custom domain); it can take a minute or two to start working.

**4. Test it**

Open `https://report.yoonsa.ng/` in a browser: it should say `report relay ok`. Then in the app:
**Report a problem…** → type a test message → **Send**. The email should arrive within a minute.

## If something fails

* The app shows the reason, and the user can still **Save to Desktop instead…** and email it.
* `npx wrangler tail` (in this folder) shows the Worker's live log, including the Cloudflare error code, e.g.
  `E_RECIPIENT_PLAN_RESTRICTED` / `E_RECIPIENT_NOT_ALLOWED` = `bugreport@yoonsa.ng` isn't verified yet (step 1);
  `E_SENDER_DOMAIN_NOT_AVAILABLE` or `E_EMAIL_SENDING_NOT_READY` = relay.yoonsa.ng isn't onboarded or ready (step 2).

## Changing it later

* Another app can use the same relay: it sends its own `app` name and `version`, which go into the subject.
* Local tests (no Cloudflare needed): `node test.mjs`, or `node dev_server.mjs` to run it on
  `http://127.0.0.1:8787` with sending simulated.
