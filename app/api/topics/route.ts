import { createTopic, listTopics } from "@/lib/db";

export const dynamic = "force-dynamic";
export function GET(request: Request) { const category = new URL(request.url).searchParams.get("category") || undefined; return Response.json({ topics: listTopics(category) }, { headers: { "cache-control": "no-store" } }); }
export async function POST(request: Request) { try { const input = await request.json(); const id = createTopic({ categoryId: Number(input.categoryId), title: input.title, body: input.body, authorName: input.authorName }); return Response.json({ id }, { status: 201 }); } catch (error) { return Response.json({ error: error instanceof Error ? error.message : "Données invalides." }, { status: 400 }); } }
