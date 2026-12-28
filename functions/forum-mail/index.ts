// POST /forum-mail {accountId, language, period, items[], unsubscribeUrl}, signed by the server of
// forum.kmerhosting.com (see _shared/forum-signature.ts and mail.ts).
// 200 {sent: true}; 204: this account receives no email; anything else: not sent. The answer never has
// the address or what the email service said.
import "jsr:@supabase/functions-js/edge-runtime.d.ts";
import { createClient } from "npm:@supabase/supabase-js@2.95.3";
import { ForumCallError, verifyForumCall } from "../_shared/forum-signature.ts";
import { postMail } from "../_shared/send-mail.ts";
import { readSummary, writeSummary } from "./mail.ts";

const db = createClient(Deno.env.get("SUPABASE_URL")!, Deno.env.get("SUPABASE_SERVICE_ROLE_KEY")!, { auth: { persistSession: false, autoRefreshToken: false } });
const FORUM = Deno.env.get("FORUM_ORIGIN") || "https://forum.kmerhosting.com";
const json = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status, headers: { "Content-Type": "application/json", "Cache-Control": "no-store" } });

Deno.serve(async (request) => {
  try {
    if (request.method !== "POST") throw new ForumCallError(405, "method_not_allowed");
    const call = await verifyForumCall(db, request, 64 * 1024);
    const summary = readSummary(call.body, FORUM);
    const [{ data: account, error: accountError }, { data: settings }, { data: token }] = await Promise.all([
      db.from("dashboard_users").select("email,full_name").eq("id", summary.accountId).eq("status", "active").not("email_verified_at", "is", null).maybeSingle(),
      db.from("dashboard_config").select("mailtrap_api_url,mailtrap_sender_email,mailtrap_sender_name").eq("id", true).single(),
      db.rpc("dashboard_get_mailtrap_token"),
    ]);
    if (accountError || !settings || !token) throw new ForumCallError(503, "unavailable");
    if (!account?.email) return new Response(null, { status: 204 });
    const { subject, html, text } = writeSummary(summary);
    const response = await postMail(settings.mailtrap_api_url, {
      method: "POST",
      headers: { Authorization: `Bearer ${token}`, "Content-Type": "application/json", Accept: "application/json" },
      body: JSON.stringify({
        from: { email: settings.mailtrap_sender_email, name: settings.mailtrap_sender_name },
        to: [{ email: account.email, name: account.full_name || account.email }],
        subject,
        text,
        html,
        // One click in the mail application (RFC 8058).
        headers: { "List-Unsubscribe": `<${summary.unsubscribeUrl}>`, "List-Unsubscribe-Post": "List-Unsubscribe=One-Click" },
        category: "forum-summary",
      }),
    });
    await response.body?.cancel();
    return response.ok ? json({ sent: true }) : json({ error: "not_sent" }, 502);
  } catch (error) {
    if (error instanceof ForumCallError) return json({ error: error.code }, error.status);
    console.error("forum-mail failed", error);
    return json({ error: "internal_error" }, 500);
  }
});
