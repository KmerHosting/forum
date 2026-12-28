// The optional summary of forum.kmerhosting.com: a member's unread notifications, once a day or once a
// week, for those who asked for it. The forum's server knows accounts by their id only; the address is
// looked up here and never goes back to it.
import { EMAIL_BRAND, type EmailLanguage, emailParagraphs, emailShell, escapeHtml } from "../_shared/email-layout.ts";
import { ForumCallError } from "../_shared/forum-signature.ts";

export type Item = { kind: string; actor: string | null; title: string; url: string };
export type Summary = { accountId: string; language: EmailLanguage; period: "daily" | "weekly"; items: Item[]; unsubscribeUrl: string };

const UUID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
const HANDLE_RE = /^[A-Za-z0-9_-]{2,30}$/;

type Words = { subject: { daily: string; weekly: string }; intro: string; unsubscribe: string; reason: string; kinds: Record<string, string>; other: string };
const TEXTS: Record<EmailLanguage, Words> = {
  en: {
    subject: { daily: "Your KmerHosting Community summary for today", weekly: "Your KmerHosting Community summary for this week" },
    intro: "Here is what you have not read yet in the community.",
    unsubscribe: "Stop these summaries",
    reason: "You are receiving this email because you turned on the summary in your community settings.",
    other: "There is news in this topic:",
    kinds: {
      reply: "{actor} replied in this topic:",
      mention: "{actor} mentioned you in this topic:",
      quote: "{actor} quoted you in this topic:",
      solution: "Your reply was accepted as the solution in this topic:",
      reaction: "{actor} reacted to your post in this topic:",
      vote: "Your post received a vote in this topic:",
      new_topic: "{actor} started this topic:",
      idea_status: "The status of this idea has changed:",
      post_approved: "Your post is now public in this topic:",
    },
  },
  "zh-Hans": {
    subject: { daily: "您今天的 KmerHosting 社区摘要", weekly: "您本周的 KmerHosting 社区摘要" },
    intro: "以下是您在社区中尚未阅读的内容。",
    unsubscribe: "停止接收摘要",
    reason: "您收到此邮件，是因为您在社区设置中开启了摘要。",
    other: "此主题有新动态：",
    kinds: {
      reply: "{actor} 回复了此主题：",
      mention: "{actor} 在此主题中提到了您：",
      quote: "{actor} 在此主题中引用了您的内容：",
      solution: "您的回复已被采纳为此主题的解决方案：",
      reaction: "{actor} 对您在此主题中的帖子作出了回应：",
      vote: "您在此主题中的帖子收到了投票：",
      new_topic: "{actor} 发布了此主题：",
      idea_status: "此建议的状态已更新：",
      post_approved: "您在此主题中的帖子现已公开：",
    },
  },
  "zh-Hant": {
    subject: { daily: "您今天的 KmerHosting 社群摘要", weekly: "您本週的 KmerHosting 社群摘要" },
    intro: "以下是您在社群中尚未閱讀的內容。",
    unsubscribe: "停止接收摘要",
    reason: "您收到此郵件，是因為您在社群設定中開啟了摘要。",
    other: "此主題有新動態：",
    kinds: {
      reply: "{actor} 回覆了此主題：",
      mention: "{actor} 在此主題中提到了您：",
      quote: "{actor} 在此主題中引用了您的內容：",
      solution: "您的回覆已被採納為此主題的解決方案：",
      reaction: "{actor} 對您在此主題中的貼文作出了回應：",
      vote: "您在此主題中的貼文收到了投票：",
      new_topic: "{actor} 發布了此主題：",
      idea_status: "此建議的狀態已更新：",
      post_approved: "您在此主題中的貼文現已公開：",
    },
  },
};

/** The request, or an error: every link must be a page of the forum. */
export function readSummary(body: Uint8Array, forumOrigin: string): Summary {
  const invalid = () => new ForumCallError(400, "invalid_request");
  let value: Record<string, unknown>;
  try {
    value = JSON.parse(new TextDecoder().decode(body));
  } catch {
    throw invalid();
  }
  const ours = (url: unknown): url is string => typeof url === "string" && url.length < 1_000 && url.startsWith(`${forumOrigin}/`);
  if (!value || !UUID_RE.test(String(value.accountId)) || !Array.isArray(value.items) || !value.items.length || value.items.length > 20 || !ours(value.unsubscribeUrl)) throw invalid();
  const items = value.items.map((item): Item => {
    if (!item || typeof item.kind !== "string" || typeof item.title !== "string" || !ours(item.url)) throw invalid();
    return { kind: item.kind, actor: typeof item.actor === "string" && HANDLE_RE.test(item.actor) ? item.actor : null, title: item.title.slice(0, 200), url: item.url };
  });
  const language = Object.hasOwn(TEXTS, String(value.language)) ? value.language as EmailLanguage : "en";
  return { accountId: String(value.accountId), language, period: value.period === "weekly" ? "weekly" : "daily", items, unsubscribeUrl: value.unsubscribeUrl };
}

function sentence(words: Words, item: Item) {
  const text = Object.hasOwn(words.kinds, item.kind) ? words.kinds[item.kind] : words.other;
  if (!text.includes("{actor}")) return text;
  return item.actor ? text.replace("{actor}", item.actor) : words.other;
}

/** Subject, HTML and plain text of a summary. */
export function writeSummary(summary: Summary) {
  const words = TEXTS[summary.language];
  const subject = words.subject[summary.period];
  const style = `margin:0 0 16px;font-family:-apple-system,BlinkMacSystemFont,'Segoe UI',Roboto,Helvetica,Arial,sans-serif;font-size:15px;line-height:24px;color:${EMAIL_BRAND.text}`;
  const items = summary.items.map((item) =>
    `<p style="${style}">${escapeHtml(sentence(words, item))}<br><a href="${escapeHtml(item.url)}" target="_blank" style="color:${EMAIL_BRAND.color}">${escapeHtml(item.title)}</a></p>`
  );
  const stop = `<p style="${style};font-size:13px"><a href="${escapeHtml(summary.unsubscribeUrl)}" target="_blank" style="color:${EMAIL_BRAND.muted}">${words.unsubscribe}</a></p>`;
  return {
    subject,
    html: emailShell({ title: subject, preheader: words.intro, bodyHtml: emailParagraphs(words.intro) + items.join("") + stop, reason: words.reason, language: summary.language }),
    text: [words.intro, ...summary.items.map((item) => `${sentence(words, item)}\n${item.title}\n${item.url}`), `${words.unsubscribe}: ${summary.unsubscribeUrl}`, words.reason].join("\n\n"),
  };
}
