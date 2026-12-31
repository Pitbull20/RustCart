import { Picture } from "./Picture";
import css from "./PictureChoice.module.css";

interface Props {
  label: string;
  pictures: { id: string; name: string }[];
  /** Without it a click means "this one", and nothing stays marked. */
  chosen?: string[];
  onPick: (id: string) => void;
}
/** Pictures to be marked by a click. */
export function PictureChoice({ label, pictures, chosen, onPick }: Props) {
  return (
    <ul className={css.grid} aria-label={label}>
      {pictures.map(({ id, name }) => (
        <li key={id}>
          <button type="button" title={name} aria-pressed={chosen?.includes(id)} onClick={() => onPick(id)}>
            <Picture id={id} wide alt={name} />
          </button>
        </li>
      ))}
    </ul>
  );
}
