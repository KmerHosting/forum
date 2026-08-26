import { currentUser } from "@/lib/auth";
import { createReport } from "@/lib/db";

export async function POST(request: Request) { const user = await currentUser(); if (!user) return Response.json({ error: "Connectez-vous pour signaler un contenu." }, { status: 401 }); try { const input = await request.json(); const id = createReport({ topicId: input.topicId ? Number(input.topicId) : undefined, replyId: input.replyId ? Number(input.replyId) : undefined, reporterId: user.id, reason: input.reason }); return Response.json({ id }, { status: 201 }); } catch (error) { return Response.json({ error: error instanceof Error ? error.message : "Signalement impossible." }, { status: 400 }); } }
