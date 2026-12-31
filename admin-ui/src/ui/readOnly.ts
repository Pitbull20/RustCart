import { createContext, useContext } from "react";

/**
 * For those who may look but not change. A disabled `<fieldset>` would do it too, but together with the fields it takes
 * away the buttons that only show something: another language, details of a variant.
 */
export const ReadOnly = createContext(false);
export const useReadOnly = () => useContext(ReadOnly);
