import type { Receipt } from "@deskcheck/protocol";

/** The hash, grouped in fours so a student can read it out or compare it. */
function groupHash(hex: string): string {
  return hex.match(/.{1,4}/g)?.join(" ") ?? hex;
}

export function ReceiptCard({ receipt }: { receipt: Receipt }) {
  const when = new Date(receipt.submitted_at);
  return (
    <dl className="receipt">
      <dt>Submitted</dt>
      <dd>
        {when.toLocaleDateString(undefined, { weekday: "long", month: "long", day: "numeric" })} at{" "}
        {when.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit", second: "2-digit" })}
      </dd>
      <dt>Answered</dt>
      <dd>
        {receipt.answered} of {receipt.total} questions
      </dd>
      <dt>Fingerprint</dt>
      <dd className="mono receipt__hash dk-selectable">{groupHash(receipt.answers_sha256)}</dd>
    </dl>
  );
}
