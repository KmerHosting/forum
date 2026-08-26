import { createTopic, listTopics } from "@/lib/db";
import { currentUser } from "@/lib/auth";

export const dynamic = "force-dynamic";
export async function GET(request: Request) { const params = new URL(request.url).searchParams; const result = listTopics(params.get("category") || undefined, params.get("q") || undefined, Number(params.get("page") || 1)); return Response.json(result, { headers: { "cache-control": "no-store" } }); }
export async function POST(request: Request) { try { const user = await currentUser(); if (!user) return Response.json({ error: "Connectez-vous pour créer une discussion." }, { status: 401 }); const input = await request.json(); const id = createTopic({ categoryId: Number(input.categoryId), title: input.title, body: input.body, authorName: user.username, authorId: user.id }); return Response.json({ id }, { status: 201 }); } catch (error) { return Response.json({ error: error instanceof Error ? error.message : "Données invalides." }, { status: 400 }); } }
