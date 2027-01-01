import { describe, expect, test } from "vitest";
import en from "../../i18n/en";
import uk from "../../i18n/uk";

// The server sends these as codes, and a code without a text would be shown as it is. The types cannot see that.
const events = (
  "placed paid authorized processing payment_failed refund_asked refunded refund_failed refund_unclear " +
  "capture_failed capture_unclear hold_lost overpaid payment_unclear chargeback chargeback_won let_go money_left revived shipped cancelled note letter no_letter letter_refused"
).split(" ");
const letters = "placed shipped cancelled note paid refunded new_order attention".split(" ");
const money = "unpaid pending authorized partially_paid paid overpaid partially_refunded refunded".split(" ");
// The last two are made up here: cash and bank accounts are not processed by anybody.
const payments = "created action_required pending authorized captured failed cancelled awaited partly".split(" ");
const operations = "authorize capture refund void chargeback chargeback_reversal".split(" ");
const operationStates = "pending succeeded failed".split(" ");

describe.each([
  ["en", en],
  ["uk", uk],
])("money in %s", (_, { orders: o }) => {
  test.each([
    ["events", events, o.events],
    ["letters", letters, o.lettersAbout],
    ["states of the money of an order", money, o.money],
    ["states of a payment", payments, o.paymentStates],
    ["operations", operations, o.operations],
    ["states of an operation", operationStates, o.operationStates],
  ])("all %s have a text", (_, codes, texts) => {
    expect(codes.filter((c) => !texts[c])).toEqual([]);
  });
});
