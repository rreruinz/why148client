// Sign in to the tracking website. All routes are GET.
//
//   /api/auth?action=discord   "Connect with Discord": sends the browser to Discord (needs discord.clientSecret)
//   /api/auth?code=..&state=.. where Discord sends the browser back (register https://YOUR-SITE/api/auth
//                              under Developer Portal -> OAuth2 -> Redirects)
//   /api/auth?action=start     "Connect with the bot": makes a one-time code for THIS browser (JSON)
//   /api/auth?action=poll      the page asks "did the bot approve my code yet?" (JSON)
//   /api/auth?action=logout    sign out
//
// Whoever signs in must be the owner or a verified user (/usable). Anybody else gets a "not verified" page.
// Redis cost: Connect with Discord = 0 commands (the whitelist check is remembered for 30s),
// Connect with the bot = 1 command per poll (every 3 seconds, at most ~3 minutes) + 1 when approved.
const config = require("../config");
const redis = require("../lib/redis");
const session = require("../lib/session");
const mem = require("../lib/mem");
const { canUse } = require("../lib/access");
const { messageHtml } = require("../lib/logsPage");
const { isPlaceholder } = require("../lib/util");

const API = "https://discord.com/api/v10";

function send(res, status, type, body) {
  res.setHeader("Content-Type", type);
  res.setHeader("Cache-Control", "no-store");
  res.setHeader("X-Content-Type-Options", "nosniff");
  return res.status(status).send(body);
}

function page(res, status, title, text) {
  return send(res, status, "text/html; charset=utf-8", messageHtml(title, text, status >= 400 ? status : 0));
}

function json(res, status, obj) {
  return send(res, status, "application/json; charset=utf-8", JSON.stringify(obj));
}

function redirect(res, url) {
  res.setHeader("Cache-Control", "no-store");
  res.setHeader("Location", url);
  return res.status(302).send("");
}

// The address of this site. It must match the redirect you registered in the Developer Portal.
function siteBase(req) {
  const fixed = String(config.siteUrl || "").trim().replace(/\/+$/, "");
  if (fixed && !isPlaceholder(fixed)) return fixed;
  return "https://" + (req.headers["x-forwarded-host"] || req.headers.host);
}

// ---------------------------------------------------------------- A) Connect with Discord
function oauthStart(req, res, q) {
  if (!session.oauthReady()) {
    return page(
      res,
      400,
      "Discord sign in is not set up",
      "The owner has not added the Discord client secret yet. Go back and use Connect with the bot instead."
    );
  }
  if (!mem.limit("oauth-start", 60, 60000)) return page(res, 429, "Slow down", "Too many attempts. Try again in a minute.");
  const consent = q.consent === "1";
  const st = session.createOAuthState(consent);
  const params = new URLSearchParams({
    client_id: String(config.discord.applicationId).trim(),
    response_type: "code",
    scope: "identify",
    redirect_uri: siteBase(req) + "/api/auth",
    state: st.state,
    // Skip Discord's approve screen for people who approved this site before.
    prompt: consent ? "consent" : "none",
  });
  res.setHeader("Set-Cookie", st.cookie);
  return redirect(res, "https://discord.com/oauth2/authorize?" + params.toString());
}

async function oauthCallback(req, res, q) {
  if (!mem.limit("oauth-callback", 60, 60000)) return page(res, 429, "Slow down", "Too many attempts. Try again in a minute.");

  // The state in the URL must match the cookie of THIS browser, or somebody is feeding us a foreign sign in.
  const st = session.checkOAuthState(req, String(q.state || ""));
  if (!st) {
    return page(res, 400, "Sign in expired", "That sign in did not start in this browser, or it took too long. Go back and press Connect again.");
  }
  res.setHeader("Set-Cookie", session.clearOAuthCookie());

  if (q.error) {
    // prompt=none cannot work the first time: ask again with the approve screen
    if (!st.consent && ["interaction_required", "consent_required", "login_required"].indexOf(String(q.error)) >= 0) {
      return redirect(res, "/api/auth?action=discord&consent=1");
    }
    return page(res, 400, "Sign in cancelled", "Discord did not sign you in (" + String(q.error).slice(0, 60) + "). Go back and try again.");
  }

  let user;
  try {
    const tr = await fetch(API + "/oauth2/token", {
      method: "POST",
      headers: { "Content-Type": "application/x-www-form-urlencoded" },
      body: new URLSearchParams({
        client_id: String(config.discord.applicationId).trim(),
        client_secret: String(config.discord.clientSecret).trim(),
        grant_type: "authorization_code",
        code: String(q.code),
        redirect_uri: siteBase(req) + "/api/auth",
      }),
      signal: AbortSignal.timeout(6000),
    });
    if (!tr.ok) {
      console.error("discord token exchange failed:", tr.status, (await tr.text()).slice(0, 200));
      return page(res, 502, "Discord said no", "Discord did not accept the sign in (" + tr.status + "). Check the client secret and that the redirect URL is registered, then try again.");
    }
    const tok = await tr.json();
    const ur = await fetch(API + "/users/@me", {
      headers: { Authorization: "Bearer " + tok.access_token },
      signal: AbortSignal.timeout(6000),
    });
    if (!ur.ok) return page(res, 502, "Discord said no", "Could not read your Discord account (" + ur.status + "). Try again.");
    user = await ur.json();
  } catch (e) {
    console.error(e);
    return page(res, 502, "Discord did not answer", "Discord took too long. Go back and try again.");
  }

  const uid = String(user.id || "");
  const name = String(user.global_name || user.username || "");
  if (!/^\d{5,25}$/.test(uid)) return page(res, 502, "Discord said no", "Discord sent an unexpected answer. Try again.");

  if (!(await canUse(uid))) {
    // signing in for the desktop app? tell it "not whitelisted" (the poll checks the whitelist again)
    const waiting = /(?:^|;\s*)fb_app=([A-HJ-NP-Z2-9]{8})(?:;|$)/.exec(String(req.headers.cookie || ""));
    if (waiting) await redis.set(session.connectKey(waiting[1]), uid, 300);
    return page(
      res,
      403,
      "You are not whitelisted",
      "Discord says you are " + name + " (id " + uid + "). That account is not verified for this bot. Send that id to the owner and ask them to run /usable."
    );
  }
  res.setHeader("Set-Cookie", [session.createSessionCookie(uid, name), session.clearOAuthCookie()]);
  // signing in for the desktop app? go back to its approve page (see api/app.js)
  const app = /(?:^|;\s*)fb_app=([A-HJ-NP-Z2-9]{8})(?:;|$)/.exec(String(req.headers.cookie || ""));
  return redirect(res, app ? "/api/app?code=" + app[1] : "/api/logs");
}

// ---------------------------------------------------------------- B) Connect with the bot
function codeStart(req, res) {
  if (!mem.limit("code-start", 60, 60000)) return json(res, 429, { error: "Too many attempts. Try again in a minute." });
  const p = session.createPending();
  res.setHeader("Set-Cookie", p.cookie);
  return json(res, 200, { code: session.formatCode(p.code), expiresAt: p.expiresAt });
}

async function codePoll(req, res) {
  const p = session.pendingFromRequest(req);
  if (!p) return json(res, 401, { status: "expired" });
  // At most one Redis read per browser every 2 seconds, and a cap for the whole instance.
  if (!mem.limit("poll:" + p.nonce, 1, 2000)) return json(res, 200, { status: "waiting" });
  if (!mem.limit("poll-all", 60, 10000)) return json(res, 429, { status: "waiting" });

  const uid = await redis.getdel(session.connectKey(p.code));
  if (!uid) return json(res, 200, { status: "waiting" });
  if (!(await canUse(String(uid)))) return json(res, 200, { status: "denied", id: String(uid) });

  res.setHeader("Set-Cookie", [session.createSessionCookie(uid, ""), session.clearPendingCookie()]);
  return json(res, 200, { status: "ok" });
}

// ---------------------------------------------------------------- router
module.exports = async (req, res) => {
  if (req.method !== "GET" && req.method !== "HEAD") return res.status(405).send("Method not allowed");
  const q = req.query || {};
  try {
    if (q.code || q.error) return await oauthCallback(req, res, q);
    switch (String(q.action || "")) {
      case "discord":
        return oauthStart(req, res, q);
      case "start":
        return codeStart(req, res);
      case "poll":
        return await codePoll(req, res);
      case "logout":
        res.setHeader("Set-Cookie", session.clearAll());
        return page(res, 200, "Signed out", "You are signed out. Open the site and press Connect whenever you want to come back.");
      default:
        return redirect(res, "/api/logs");
    }
  } catch (e) {
    console.error(e);
    if (q.action === "poll" || q.action === "start") return json(res, 500, { status: "error", error: "server error" });
    return page(res, 500, "Something went wrong", e && e.message ? e.message : "Unknown error");
  }
};
