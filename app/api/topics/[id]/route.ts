import { createReply, getTopic } from "@/lib/db";
import { currentUser } from "@/lib/auth";

export const dynamic = "force-dynamic";
function topicId(value: string) { const id = Number(value); return Number.isInteger(id) && id > 0 ? id : undefined; }
export function GET(_request: Request, context: { params: Promise<{ id: string }> }) { return context.params.then(({ id: raw }) => { const id = topicId(raw); const result = id ? getTopic(id) : undefined; return result ? Response.json(result, { headers: { "cache-control": "no-store" } }) : Response.json({ error: "Discussion introuvable." }, { status: 404 }); }); }
export async function POST(request: Request, context: { params: Promise<{ id: string }> }) { try { const user = await currentUser(); if (!user) return Response.json({ error: "Connectez-vous pour répondre." }, { status: 401 }); const { id: raw } = await context.params; const id = topicId(raw); if (!id) return Response.json({ error: "Discussion introuvable." }, { status: 404 }); const input = await request.json(); const replyId = createReply(id, { body: input.body, authorName: user.username, authorId: user.id }); return Response.json({ id: replyId }, { status: 201 }); } catch (error) { return Response.json({ error: error instanceof Error ? error.message : "Données invalides." }, { status: 400 }); } }
