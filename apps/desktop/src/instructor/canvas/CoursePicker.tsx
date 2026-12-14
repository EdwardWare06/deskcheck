import { useState } from "react";
import type { CanvasCourse } from "@deskcheck/protocol";
import { Banner, Button, Progress } from "@deskcheck/ui";
import { useResource } from "../data";
import { canvasCoursesResource, courseLabel } from "./data";

/**
 * A select of the courses the instructor teaches. This term's courses come
 * first; other terms are one click away.
 */
export function CoursePicker({
  value,
  onChange,
  label = "Course",
}: {
  value: string | null;
  onChange(course: CanvasCourse | null): void;
  label?: string;
}) {
  const courses = useResource(canvasCoursesResource);
  const [showAll, setShowAll] = useState(false);

  if (courses.error && !courses.data) {
    return (
      <Banner tone="danger" title="Couldn't load your Canvas courses">
        {courses.error}{" "}
        <Button size="sm" variant="ghost" onClick={() => void courses.refresh()}>
          Try again
        </Button>
      </Banner>
    );
  }
  if (!courses.data) return <Progress label="Loading your Canvas courses" />;

  const current = courses.data.filter((c) => c.current);
  const selected = courses.data.find((c) => c.id === value);
  // Always offer the selected course, even from another term.
  const list = showAll || current.length === 0 ? courses.data : current;
  const shown = selected && !list.includes(selected) ? [selected, ...list] : list;
  const terms = [...new Set(shown.map((c) => c.term ?? "No term"))];

  return (
    <label className="dk-field">
      <span className="dk-field__label">{label}</span>
      <select
        className="dk-input dk-select"
        value={value ?? ""}
        onChange={(e) => onChange(courses.data!.find((c) => c.id === e.target.value) ?? null)}
      >
        <option value="" disabled>
          {shown.length === 0 ? "You don't teach any courses in Canvas" : "Choose a course"}
        </option>
        {terms.map((t) => (
          <optgroup key={t} label={t}>
            {shown
              .filter((c) => (c.term ?? "No term") === t)
              .map((c) => (
                <option key={c.id} value={c.id}>
                  {courseLabel(c)}
                  {c.students != null ? ` (${c.students} students)` : ""}
                </option>
              ))}
          </optgroup>
        ))}
      </select>
      <span className="dk-field__hint">
        {current.length > 0 && current.length < courses.data.length && (
          <button type="button" className="link-button" onClick={() => setShowAll(!showAll)}>
            {showAll ? "Only this term" : `Show other terms (${courses.data.length - current.length} more)`}
          </button>
        )}{" "}
        <button type="button" className="link-button" onClick={() => void courses.refresh()}>
          Reload from Canvas
        </button>
      </span>
    </label>
  );
}
