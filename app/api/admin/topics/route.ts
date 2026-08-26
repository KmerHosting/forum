import { canModerate, currentUser } from "@/lib/auth";
import { listTopics } from "@/lib/db";

export const dynamic = "force-dynamic";
export async function GET(request: Request) { const user = await currentUser(); if (!canModerate(user)) return Response.json({ error: "Accès refusé." }, { status: 403 }); const params = new URL(request.url).searchParams; return Response.json(listTopics(undefined, params.get("q") || undefined, Number(params.get("page") || 1))); }
