import { useState, type FormEvent } from "react";
import type { ResumeInfo } from "@deskcheck/protocol";
import { Banner, Button, Icon, TextField } from "@deskcheck/ui";
import { pastExams, type PastExam } from "../history";
import { confusableHint, formatJoinCode, isCompleteJoinCode, rawJoinCode } from "../joinCode";
import { PreflightChecklist } from "./Preflight";
import { ReceiptCard } from "./Receipt";

export interface JoinRequest {
  code: string;
  name: string;
  studentId: string;
  /** Typed by the student when automatic discovery can't work. */
  address?: string;
}

const IDENTITY_KEY = "deskcheck.identity";

function savedIdentity(): { name: string; studentId: string } {
  try {
    const v = JSON.parse(localStorage.getItem(IDENTITY_KEY) ?? "{}");
    return {
      name: typeof v.name === "string" ? v.name : "",
      studentId: typeof v.studentId === "string" ? v.studentId : "",
    };
  } catch {
    return { name: "", studentId: "" };
  }
}

export function Home({
  onJoin,
  onPractice,
  onForget,
  resume,
  error,
  busy,
}: {
  onJoin(req: JoinRequest): void;
  onPractice(): void;
  /** Discard the unfinished session in `resume`. */
  onForget(): void;
  resume?: ResumeInfo | null;
  error?: string | null;
  busy?: boolean;
}) {
  const initial = savedIdentity();
  const [code, setCode] = useState("");
  const [typed, setTyped] = useState("");
  const [name, setName] = useState(initial.name);
  const [studentId, setStudentId] = useState(initial.studentId);
  const [address, setAddress] = useState("");
  const [touched, setTouched] = useState(false);

  const codeHint = confusableHint(typed);
  const codeError = touched && !isCompleteJoinCode(code) ? "Enter all six characters of the code." : null;
  const nameError = touched && !name.trim() ? "Enter your name as your instructor knows it." : null;
  const idError = touched && !studentId.trim() ? "Enter your student ID." : null;

  const submit = (e: FormEvent) => {
    e.preventDefault();
    setTouched(true);
    if (!isCompleteJoinCode(code) || !name.trim() || !studentId.trim()) return;
    localStorage.setItem(IDENTITY_KEY, JSON.stringify({ name: name.trim(), studentId: studentId.trim() }));
    onJoin({
      code: rawJoinCode(code),
      name: name.trim(),
      studentId: studentId.trim(),
      address: address.trim() || undefined,
    });
  };

  const rejoin = () => {
    if (!resume) return;
    onJoin({
      code: resume.code,
      name: resume.name,
      studentId: resume.student_id,
      address: resume.address ?? undefined,
    });
  };

  return (
    <div className="home">
      <div className="home__primary">
        {resume && (
          <Banner
            tone="warn"
            title={`You were taking ${resume.exam_title ?? `exam ${formatJoinCode(resume.code)}`}`}
            actions={
              <>
                <Button variant="primary" size="sm" onClick={rejoin}>
                  Return to exam
                </Button>
                <Button variant="ghost" size="sm" onClick={onForget}>
                  Discard
                </Button>
              </>
            }
          >
            Deskcheck closed before you submitted. Your work is saved on this computer; return to the exam to continue
            where you left off.
          </Banner>
        )}
        <section className="dk-card home__join" aria-labelledby="join-heading">
          <div className="home__join-body">
            <h1 id="join-heading" className="page-title">
              Join an exam
            </h1>
            <p className="page-lede">Enter the code your instructor is showing.</p>

            <form className="home__form" onSubmit={submit} noValidate>
              <TextField
                label="Exam code"
                className="join-code-input"
                value={code}
                placeholder="ABC-123"
                autoFocus
                mono
                spellCheck={false}
                autoComplete="off"
                autoCapitalize="characters"
                inputMode="text"
                aria-label="Exam code"
                onChange={(e) => {
                  setTyped(e.target.value.slice(-1));
                  setCode(formatJoinCode(e.target.value));
                }}
                hint={codeHint ?? "Six letters and numbers, like K7M-4QX."}
                error={codeError}
              />
              <div className="home__identity">
                <TextField
                  label="Your name"
                  value={name}
                  autoComplete="name"
                  onChange={(e) => setName(e.target.value)}
                  error={nameError}
                />
                <TextField
                  label="Student ID"
                  value={studentId}
                  autoComplete="off"
                  spellCheck={false}
                  onChange={(e) => setStudentId(e.target.value)}
                  error={idError}
                />
              </div>
              <details className="home__address">
                <summary className="small muted">Can't connect?</summary>
                <TextField
                  label="Instructor's address"
                  value={address}
                  mono
                  spellCheck={false}
                  autoComplete="off"
                  placeholder="10.0.4.12"
                  onChange={(e) => setAddress(e.target.value)}
                  hint="Only needed if joining by code doesn't work. Your instructor will give you the address of their computer or of a relay (https://…)."
                />
              </details>
              {error && (
                <Banner tone="danger" title="Couldn't join">
                  {error}
                </Banner>
              )}
              <div>
                <Button type="submit" variant="primary" size="lg" disabled={busy}>
                  {busy ? "Connecting…" : "Join exam"}
                </Button>
              </div>
            </form>
          </div>
          <ol className="steps" aria-label="How joining works">
            <li>
              <span className="steps__n">1</span>
              <span className="steps__title">Enter the code</span>
              <span className="steps__text">From your instructor's screen, with your name and ID.</span>
            </li>
            <li>
              <span className="steps__n">2</span>
              <span className="steps__title">Wait to start</span>
              <span className="steps__text">You'll be in a waiting room until your instructor begins.</span>
            </li>
            <li>
              <span className="steps__n">3</span>
              <span className="steps__title">Take the exam</span>
              <span className="steps__text">It fills the screen; your work saves as you go.</span>
            </li>
          </ol>
        </section>
      </div>

      <aside className="home__side">
        <section className="dk-card home__card">
          <PreflightChecklist />
        </section>

        <section className="dk-card home__card home__practice" aria-labelledby="practice-heading">
          <div className="home__practice-icon" aria-hidden>
            <Icon name="mortar-board" />
          </div>
          <div>
            <h2 id="practice-heading" className="section-title">
              New to Deskcheck?
            </h2>
            <p className="muted">Take a short practice exam to get used to the editor before the real thing.</p>
            <Button size="sm" className="home__practice-button" onClick={onPractice}>
              Try a practice exam <Icon name="arrow-right" />
            </Button>
          </div>
        </section>

        <PastExams />
      </aside>
    </div>
  );
}

function PastExams() {
  const [list] = useState(pastExams);
  const [open, setOpen] = useState<PastExam | null>(null);
  if (list.length === 0) return null;
  return (
    <section className="dk-card home__card">
      <h2 className="section-title">Your submitted exams</h2>
      <ul className="past-exams">
        {list.slice(0, 5).map((e) => (
          <li key={e.receipt.answers_sha256}>
            <button
              type="button"
              className="past-exams__item"
              aria-expanded={open === e}
              onClick={() => setOpen(open === e ? null : e)}
            >
              <Icon name="pass-filled" className="ok" />
              <span className="past-exams__main">
                <span className="past-exams__title">{e.title}</span>
                <span className="muted small">
                  {e.course ? `${e.course} · ` : ""}
                  {new Date(e.receipt.submitted_at).toLocaleDateString(undefined, { month: "short", day: "numeric" })}
                </span>
              </span>
              <Icon name={open === e ? "chevron-up" : "chevron-down"} className="muted" />
            </button>
            {open === e && (
              <div className="past-exams__receipt">
                <ReceiptCard receipt={e.receipt} />
              </div>
            )}
          </li>
        ))}
      </ul>
      <p className="muted small">
        Receipts stay on this computer, in case you ever need to show your submission went through.
      </p>
    </section>
  );
}
