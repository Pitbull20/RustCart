import { useEffect, useState } from "react";
import { TextField } from "./Field";

/** Long enough to type the next letter. */
const PAUSE = 300;

interface Props {
  label: string;
  /** What the list is looked through by now. */
  value: string;
  onChange: (q: string) => void;
}
/** Searches while one is typing. What is being looked for lives outside, usually in the address. */
export function SearchField({ label, value, onChange }: Props) {
  const [text, setText] = useState(value);
  const [seen, setSeen] = useState(value);
  // It has changed by itself: the person has gone back or has cleared the filters.
  if (value !== seen) {
    setSeen(value);
    if (value !== text.trim()) setText(value);
  }
  useEffect(() => {
    if (text.trim() === value) return;
    const timer = setTimeout(() => onChange(text.trim()), PAUSE);
    return () => clearTimeout(timer);
  }, [text, value, onChange]);
  return (
    <TextField
      label={label}
      hideLabel
      placeholder={label}
      type="search"
      autoComplete="off"
      wide
      value={text}
      onChange={setText}
      onEnter={() => onChange(text.trim())}
    />
  );
}
