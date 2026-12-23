// Approves a Why148 Client sign in.   /api/app?code=ABCD-2345
//
// The desktop app gets a code from /api/auth?action=start and opens this page. A signed in, whitelisted
// user presses Approve, which stores the same key that /connect in Discord stores. The app then picks up
// its session through /api/auth?action=poll.
const config = require("../config");
const session = require("../lib/session");
const redis = require("../lib/redis");
const mem = require("../lib/mem");
const { canUse } = require("../lib/access");
const t = require("../lib/theme");

function view(res, status, title, text, extra) {
  res.setHeader("Content-Type", "text/html; charset=utf-8");
  res.setHeader("Cache-Control", "no-store");
  res.setHeader("X-Content-Type-Options", "nosniff");
  res.setHeader("X-Frame-Options", "DENY");
  res.setHeader("Referrer-Policy", "same-origin"); // "no-referrer" would blank the Origin header on POST
  return res.status(status).send(
    t.page('<main class="wrap err-page"><h1>' + t.esc(title) + "</h1><p>" + t.esc(text) + "</p>" + (extra || "") + "</main>")
  );
}

// remembers the code while the browser goes to Discord and back (read by api/auth.js)
const appCookie = (value, age) => "fb_app=" + value + "; Path=/api/auth; HttpOnly; Secure; SameSite=Lax; Max-Age=" + age;

function sameOrigin(req) {
  try {
    return new URL(String(req.headers.origin || "")).host === String(req.headers["x-forwarded-host"] || req.headers.host);
  } catch (e) {
    return false;
  }
}

// GET /api/app?me=1 : name and picture of the signed in account, for the app's sidebar.
async function me(req, res) {
  res.setHeader("Cache-Control", "no-store");
  const sess = session.sessionFromRequest(req);
  if (!sess || !(await canUse(sess.uid))) return res.status(401).json({ error: "not signed in" });
  const u = await mem.memo("appme:" + sess.uid, 600000, async () => {
    const r = await fetch("https://discord.com/api/v10/users/" + sess.uid, {
      headers: { Authorization: "Bot " + String(config.discord.botToken).trim() },
      signal: AbortSignal.timeout(4000),
    });
    if (!r.ok) throw new Error("discord " + r.status);
    return r.json();
  });
  return res.status(200).json({
    id: sess.uid,
    username: String(u.username || ""),
    display: String(u.global_name || u.username || ""),
    avatar: u.avatar || null,
  });
}

module.exports = async (req, res) => {
  const isPost = req.method === "POST";
  if (!isPost && req.method !== "GET") return res.status(405).send("Method not allowed");
  try {
    if (!isPost && req.query && req.query.me) return await me(req, res);
    const code = session.normalizeCode(((isPost ? req.body : req.query) || {}).code);
    if (!code) return view(res, 400, "Bad code", "Press Login in the Why148 Client again.");

    const sess = session.sessionFromRequest(req);
    if (!sess || !(await canUse(sess.uid))) {
      // tell the waiting app "not whitelisted" (/api/auth checks the whitelist again)
      if (sess) await redis.set(session.connectKey(code), sess.uid, 300);
      res.setHeader("Set-Cookie", appCookie(code, 600));
      return view(
        res,
        sess ? 403 : 200,
        sess ? "You are not whitelisted" : "Log in first",
        sess ? "Send your Discord id " + sess.uid + " to the owner." : "Log in with Discord, then approve the app.",
        sess ? "" : '<div class="cta"><a class="btn primary" href="/api/auth?action=discord">Log in with Discord</a></div>'
      );
    }

    if (!isPost) {
      return view(
        res,
        200,
        "Sign in Why148 Client?",
        "Approve only if the app on YOUR PC shows the code " + session.formatCode(code) +
          ". If somebody sent you this link, close this page.",
        '<form method="post" action="/api/app" class="cta"><input type="hidden" name="code" value="' + code +
          '"><button class="btn primary" type="submit">Approve</button></form>'
      );
    }

    if (!sameOrigin(req)) return view(res, 403, "Blocked", "That request did not come from this site.");
    if (!mem.limit("app:" + sess.uid, 10, 60000)) return view(res, 429, "Slow down", "Try again in a minute.");
    await redis.set(session.connectKey(code), sess.uid, 300);
    res.setHeader("Set-Cookie", appCookie("", 0));
    return view(res, 200, "Approved", "Go back to Why148 Client. You can close this page.");
  } catch (e) {
    console.error(e);
    return view(res, 500, "Something went wrong", "Try again in a moment.");
  }
};
