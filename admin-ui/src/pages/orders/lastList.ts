/** What the list has shown last: from an order one goes back to the same page of the same list. */
let last = "/orders";
export const lastList = () => last;
export function setLastList(address: string) {
  last = address;
}
