import { readSummary, writeSummary } from "./mail.ts";

const FORUM = "https://forum.kmerhosting.com";
const item = { kind: "reply", actor: "anna", title: "My <b>server</b>", url: `${FORUM}/topics/1/my-server#post-2` };
const good = { accountId: "33333333-3333-4333-8333-333333333333", language: "en", period: "weekly", items: [item], unsubscribeUrl: `${FORUM}/unsubscribe?token=abc` };
const read = (value: unknown) => readSummary(new TextEncoder().encode(JSON.stringify(value)), FORUM);

function check(condition: unknown, what: string) {
  if (!condition) throw new Error(what);
}
function refused(value: unknown) {
  try {
    read(value);
    return false;
  } catch {
    return true;
  }
}

Deno.test("writes the summary with escaped titles and the forum's links", () => {
  const mail = writeSummary(read(good));
  check(mail.subject === "Your KmerHosting Community summary for this week", mail.subject);
  check(mail.html.includes("anna replied in this topic:") && mail.html.includes("My &lt;b&gt;server&lt;/b&gt;"), "text");
  check(!mail.html.includes("<b>server"), "a title is not HTML");
  check(mail.html.includes(item.url) && mail.html.includes(good.unsubscribeUrl), "links");
  check(mail.text.includes(item.url) && mail.text.includes(good.unsubscribeUrl), "plain text");
  // Only the languages of the shared layout; the others read English.
  check(writeSummary(read({ ...good, language: "zh-Hans" })).html.includes('lang="zh-Hans"'), "Chinese");
  check(writeSummary(read({ ...good, language: "fr" })).html.includes('lang="en"'), "English");
  // A name that is not a forum name is not shown.
  check(!writeSummary(read({ ...good, items: [{ ...item, actor: "visit evil.example" }] })).html.includes("evil"), "actor");
  check(writeSummary(read({ ...good, items: [{ ...item, kind: "constructor" }] })).text.includes("There is news"), "kind");
});

Deno.test("refuses links to other sites and wrong requests", () => {
  for (const value of [
    null,
    {},
    { ...good, accountId: "1" },
    { ...good, items: [] },
    { ...good, items: Array(21).fill(item) },
    { ...good, items: [null] },
    { ...good, items: [{ ...item, url: "https://evil.example/" }] },
    { ...good, items: [{ ...item, url: `${FORUM}.evil.example/` }] },
    { ...good, unsubscribeUrl: "javascript:alert(1)" },
  ]) check(refused(value), JSON.stringify(value));
});
