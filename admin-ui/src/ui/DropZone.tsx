import { type ReactNode, useRef, useState } from "react";
import css from "./DropZone.module.css";

interface Props {
  onFiles: (files: File[]) => void;
  /** Names the hidden field that opens the browser's window. */
  label: string;
  accept?: string;
  multiple?: boolean;
  compact?: boolean;
  /** `pick` opens the window for choosing files. */
  children: (pick: () => void) => ReactNode;
}

/** Files are dragged here or chosen with a button. */
export function DropZone({ onFiles, label, accept, multiple, compact, children }: Props) {
  const input = useRef<HTMLInputElement>(null);
  const [over, setOver] = useState(false);
  return (
    // biome-ignore lint/a11y/noStaticElementInteractions: dragging is an extra for the mouse, the button inside does the same
    <div
      className={css.zone}
      data-over={over || undefined}
      data-compact={compact || undefined}
      onDragOver={(e) => {
        // A picture dragged from the page itself is not a file.
        if (!e.dataTransfer.types.includes("Files")) return;
        e.preventDefault();
        setOver(true);
      }}
      onDragLeave={(e) => {
        if (!e.currentTarget.contains(e.relatedTarget as Node | null)) setOver(false);
      }}
      onDrop={(e) => {
        if (!e.dataTransfer.files.length) return;
        e.preventDefault();
        setOver(false);
        onFiles([...e.dataTransfer.files]);
      }}
    >
      {children(() => input.current?.click())}
      <input
        ref={input}
        type="file"
        aria-label={label}
        accept={accept}
        multiple={multiple}
        hidden
        onChange={(e) => {
          if (e.target.files?.length) onFiles([...e.target.files]);
          e.target.value = "";
        }}
      />
    </div>
  );
}
