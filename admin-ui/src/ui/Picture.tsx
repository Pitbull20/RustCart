import { Film, Image } from "lucide-react";
import { createContext, useContext, useState } from "react";
import css from "./Picture.module.css";

/** Which of the files shown inside are videos: there is no small copy of a video, so it is only marked. */
export const Videos = createContext<string[]>([]);

/** A small copy of a picture: originals are megabytes, and there may be fifty of them on the screen. */
export function Picture({ id, wide, alt = "" }: { id: string | null | undefined; wide?: boolean; alt?: string }) {
  const video = useContext(Videos).some((v) => v === id);
  /** The file has been deleted: this happens in the activity log. */
  const [gone, setGone] = useState<string | null>(null);
  const Icon = video ? Film : Image;
  return (
    <span className={css.box} data-wide={wide || undefined}>
      {id && !video && gone !== id ? (
        <img
          src={`/files/${id}?w=${wide ? 480 : 160}`}
          alt={alt}
          loading="lazy"
          decoding="async"
          draggable={false}
          onError={() => setGone(id)}
        />
      ) : (
        <Icon
          size={wide ? 32 : 18}
          strokeWidth={1.25}
          role={alt ? "img" : undefined}
          aria-label={alt || undefined}
          aria-hidden={!alt}
        />
      )}
    </span>
  );
}
