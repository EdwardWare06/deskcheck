import { useState } from "react";
import { Banner, Button, Icon } from "@deskcheck/ui";
import { PreflightChecklist } from "./Preflight";

const isMac = /Mac/.test(navigator.platform);

export function PracticeIntro({
  onStart,
  onBack,
  error,
  busy,
}: {
  onStart(lock: boolean): void;
  onBack(): void;
  error?: string | null;
  busy?: boolean;
}) {
  const [lock, setLock] = useState(false);

  return (
    <div className="page-wide">
      <Button variant="ghost" size="sm" icon="arrow-left" onClick={onBack} className="back-link">
        Back
      </Button>
      <header className="screen-head">
        <div className="dk-kicker">Practice</div>
        <h1 className="page-title">Try a practice exam</h1>
        <p className="page-lede">
          A short exam with every kind of question, so the real one holds no surprises. Nothing is sent to anyone.
        </p>
      </header>

      <div className="split">
        <div className="split__main">
          <ul className="fact-strip" aria-label="About this exam">
            <li>
              <span className="fact-strip__value">7</span>
              <span className="fact-strip__label">questions</span>
            </li>
            <li>
              <span className="fact-strip__value">2</span>
              <span className="fact-strip__label">coding questions</span>
            </li>
            <li>
              <span className="fact-strip__value">50</span>
              <span className="fact-strip__label">minutes, or submit early</span>
            </li>
          </ul>

          <section className="dk-card">
            <div className="dk-card__head">
              <span className="dk-card__title">
                <Icon name="lightbulb" />
                What to try
              </span>
            </div>
            <ul className="tiles">
              <li className="tile">
                <Icon name="code" />
                <span className="tile__title">An editor like VS Code</span>
                <span className="tile__text">
                  Brackets close themselves and indentation follows your code.{" "}
                  <span className="kbd-inline">{isMac ? "⌘" : "Ctrl"}+F</span> finds text. Code completion is off.
                </span>
              </li>
              <li className="tile">
                <Icon name="clippy" />
                <span className="tile__title">Copy and paste</span>
                <span className="tile__text">Works within the exam, but not from other apps.</span>
              </li>
              <li className="tile">
                <Icon name="bookmark" />
                <span className="tile__title">Mark for review</span>
                <span className="tile__text">Flag questions to come back to; the list shows what's left.</span>
              </li>
              <li className="tile">
                <Icon name="checklist" />
                <span className="tile__title">See your score</span>
                <span className="tile__text">After you submit, for the questions that are graded automatically.</span>
              </li>
            </ul>
          </section>
        </div>

        <aside className="split__side">
          <section className="dk-card start-card">
            <label className="lock-option">
              <input type="checkbox" checked={lock} onChange={(e) => setLock(e.target.checked)} />
              <div>
                <div className="lock-option__title">Lock this computer while I practice</div>
                <div className="muted small">
                  The exam fills the screen and switching apps is turned off, as in a real exam. Submitting unlocks it
                  again.
                  {isMac ? " Notifications can still appear; they don't count against you." : ""}
                </div>
              </div>
            </label>
            {error && (
              <Banner tone="danger" title="Couldn't start the practice exam">
                {error}
              </Banner>
            )}
            <Button variant="primary" size="lg" block onClick={() => onStart(lock)} disabled={busy}>
              {busy ? "Starting…" : "Start practice exam"}
            </Button>
          </section>
          <PreflightChecklist />
        </aside>
      </div>
    </div>
  );
}
