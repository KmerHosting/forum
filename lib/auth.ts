import { cookies } from "next/headers";
import { createSession, deleteSession, getUserBySession, type User } from "./db";

export const SESSION_COOKIE = "forum_session";

export async function currentUser() {
  const store = await cookies();
  return getUserBySession(store.get(SESSION_COOKIE)?.value);
}

export async function setSession(userId: number) {
  const token = createSession(userId);
  const store = await cookies();
  store.set(SESSION_COOKIE, token, { httpOnly: true, sameSite: "lax", secure: process.env.NODE_ENV === "production", path: "/", maxAge: 60 * 60 * 24 * 30 });
}

export async function clearSession() {
  const store = await cookies();
  const token = store.get(SESSION_COOKIE)?.value;
  deleteSession(token);
  store.delete(SESSION_COOKIE);
}

export function canModerate(user: User | undefined) { return !!user && (user.role === "admin" || user.role === "moderator"); }
export function isAdmin(user: User | undefined) { return user?.role === "admin"; }
