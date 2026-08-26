import { listCategories } from "@/lib/db";

export const dynamic = "force-dynamic";
export function GET() { return Response.json({ categories: listCategories() }, { headers: { "cache-control": "no-store" } }); }
