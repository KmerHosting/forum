// Sign-in to forum.kmerhosting.com with the dashboard's session (see issue.ts).
//
// POST /issue {state, codeChallenge}, from dash.kmerhosting.com/forum/sign-in/ with the person's own
// Supabase session. Answers {code, callbackUrl}. Nothing is written.
import "jsr:@supabase/functions-js/edge-runtime.d.ts";
import { createClient } from "npm:@supabase/supabase-js@2.95.3";
import { requireSupabaseUser, SupabaseUserError } from "../_shared/require-supabase-user.ts";
import { ForumAuthError, issue } from "./issue.ts";

const db = createClient(Deno.env.get("SUPABASE_URL")!, Deno.env.get("SUPABASE_SERVICE_ROLE_KEY")!, { auth: { persistSession: false, autoRefreshToken: false } });
const DASHBOARD = Deno.env.get("DASHBOARD_ORIGIN") || "https://dash.kmerhosting.com";
const FORUM = Deno.env.get("FORUM_ORIGIN") || "https://forum.kmerhosting.com";

const headers = {
  "Access-Control-Allow-Origin": DASHBOARD,
  "Access-Control-Allow-Headers": "authorization, apikey, content-type, x-client-info",
  "Access-Control-Allow-Methods": "POST, OPTIONS",
  "Cache-Control": "no-store",
  "Content-Type": "application/json; charset=utf-8",
  "Referrer-Policy": "no-referrer",
  "Vary": "Origin",
  "X-Content-Type-Options": "nosniff",
};
const json = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status, headers });
const problem = (status: number, code: string, message: string) => json({ error: { code, message } }, status);

Deno.serve(async (request) => {
  if (request.method === "OPTIONS") return new Response(null, { status: 204, headers });
  if (request.method !== "POST") return problem(405, "method_not_allowed", "Only POST is supported.");
  if (request.headers.get("origin") !== DASHBOARD) return problem(403, "origin_not_allowed", "Open the community from your dashboard.");
  if (!new URL(request.url).pathname.replace(/\/+$/, "").endsWith("/forum-auth/issue")) return problem(404, "not_found", "Unknown endpoint.");
  try {
    if (Number(request.headers.get("content-length") || 0) > 2_000) return problem(413, "invalid_request", "This request is too large.");
    const parsed = await request.json().catch(() => null);
    const body = parsed && typeof parsed === "object" && !Array.isArray(parsed) ? parsed as Record<string, unknown> : {};
    return json(await issue(request, body, {
      requireUser: (call) => requireSupabaseUser(db, call, "Sign in to open the community."),
      claims: async (token) => {
        const { data, error } = await db.auth.getClaims(token);
        return error ? null : (data?.claims ?? null) as Record<string, unknown> | null;
      },
      key: Deno.env.get("FORUM_AUTH_KEY") || "",
      forumOrigin: FORUM,
    }));
  } catch (error) {
    if (error instanceof ForumAuthError || error instanceof SupabaseUserError) return problem(error.status, error.code, error.message);
    console.error("forum-auth failed", error);
    return problem(500, "internal_error", "Unable to complete this request.");
  }
});
