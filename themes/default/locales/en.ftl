# Whole numbers are also given written in the way of the language: $count is for choosing the form,
# $count_text is for showing.
skip = Skip to content
home = Home
catalog = Catalogue
all = All
all-of = All: { $name }
sections = Sections
menu = Menu
language-and-currency = Language and currency
you-are-here = You are here
newest = New arrivals
discounted = On sale
chosen-by-us = We recommend
slides = Banners
slide = Banner { $number_text }
empty-shop = Products will appear here soon.

products = Products
products-found = { $count ->
    [one] { $count_text } product
   *[other] { $count_text } products
}
empty-category = There is nothing in this section yet.
inside = Subsections
sort = Order
sort-own = Featured
sort-newest = Newest first
sort-cheapest = Cheapest first
sort-dearest = Dearest first
sort-name = By name
sort-best = Best match first

search = Search
find = Find
suggestions = Similar to what you are looking for
everything-found = Everything found: { $count_text }
loose = Nothing has all of these words. Here is what has some of them.
nothing-found = Nothing was found. Try another word or a shorter one.
nothing-typed = Type what you are looking for: a name, a brand or an SKU.

filters = Filters
show-filtered = Show
clear-filters = Clear all
chosen-filters = Chosen filters
remove-filter = Remove
nothing-with-filters = Nothing fits these filters. Remove one of them.
price = Price
brand = Brand
range-from = from
range-to = to
chosen-from = from { $value }
chosen-to = up to { $value }
more-values = { $count_text } more
pages = Pages
page = Page { $number_text }
previous = Back
next = Next

old-price = Old price
price-from = from { $price }
no-price = Ask for the price
tax-included = tax included
tax-excluded = tax excluded
no-variants = Not on sale now
sku = SKU
other-options = other options will change
attributes = Specifications
description = Description
photos = Photos of the product
photo = Photo { $number_text }
video = Video
yes = yes
no = no

preview-store = The shop is not open yet. Only people who work here can see this page.
trying-theme = You are trying a theme on. Customers see the shop as it was.
stop-trying = Take it off
draft-blocks = These blocks are a draft. Customers do not see them.
hidden-draft = This is a draft. Only people who work in the shop can see it.
hidden-archived = This product is archived. Customers do not see it.
hidden-dates = This product is not on sale now. Customers do not see it.

missing = There is no such page
missing-about = The address may have been copied only in part, or the page has been removed.
to-home = To the first page
gone = This product is not sold any more
see-similar = See similar: { $name }
closed-draft = We are getting ready to open. Please come back a little later.
closed-maintenance = We are tidying up and will be back soon.
closed-forever = The shop is closed.

brands = Brands
by-letter = By letter
empty-brand = There is nothing of this brand right now.
no-brands = There are no brands yet.
tags = Tags
accessories = Goes well with it
related = Similar products

compare = Compare
compare-add = Compare
compare-remove = Do not compare
compare-clear = Remove all
compare-most = Up to four products fit side by side. Remove one of them.
compare-more = Add to the comparison
compare-empty = Nothing here yet. Press “Compare” next to products, and they will stand side by side.
only-differences = Only differences
not-known = not known

cart = Cart
cart-with = { $count ->
    [0] The cart is empty
    [one] Cart: { $count_text } item
   *[other] Cart: { $count_text } items
}
cart-empty = There is nothing in the cart yet.
to-goods = Go to the shop
to-cart = Add to cart
added = It is in the cart.
go-to-cart = Go to the cart
quantity = Quantity
recount = Update
take-away = Remove
sold-out = Out of stock
stock-in = In stock
stock-few = Only { $left } left
stock-order = Available to order
to-pay = To pay
goods-cost = Goods
total = Total
tax-inside = including { $name }
delivery-later = Delivery is counted at checkout.
buy-more = { $left } more, and you get “{ $name }”.
promo-code = Promo code
use-code = Apply
line-few = Only { $left } left. Choose fewer.
line-out = It is sold out. Remove it to order the rest.
line-gone = It is not sold any more. Remove it to order the rest.
line-quantity = This quantity is not sold. The nearest one is { $nearest }.
cart-fewer = There are not so many, so the cart has fewer than you asked for.
cart-out-of-stock = Sorry, it has just been sold out.
cart-not-found = This product is not sold any more.
cart-cart-is-full = There are too many different products in the cart.
cart-bad-number = Write the quantity as a number.
cart-unknown-code = There is no such promo code. Check the spelling.
cart-code-not-yet = This promo code does not work yet.
cart-code-is-over = This promo code has expired.
cart-code-used-up = This promo code has been used already.
cart-too-many-codes = There are too many promo codes. Remove one of them.
cart-too-many-attempts = Too many attempts. Try again in a few minutes.
code-min-total = { $left } more is needed
code-min-qty = { $left } more items are needed
code-no-goods = not for these goods
code-currency = does not work in this currency
code-better = another discount is better
code-nothing-left = there is nothing left to discount
code-unknown = does not work any more
code-not-yet = does not work yet
code-over = has expired
code-used-up = has been used already

# ---------- The checkout ----------
to-checkout = Go to checkout
checkout = Checkout
almost = Almost there. Please complete:
optional = optional
free = Free
who = Who receives it
delivery = Delivery
where-from = Where you are
something-else = Anything else
for-company = I am buying for a company
your-order = Your order
change-cart = Change the cart
recount-delivery = Show delivery and prices for this address
agree = I agree:
place-order = Place the order
delivery-free = Delivery will be free: “{ $name }”.
field-name = Full name
field-phone = Phone
field-email = Email
field-country = Country
field-region = State or region
field-city = City
field-postcode = Postcode
field-line1 = Street, house, apartment
field-line2 = Entrance, floor, door code
field-branch = Post office or parcel locker
field-company = Company
field-tax-number = Tax number
field-comment = A note about the order
field-shipping = How to deliver
field-payment = Payment
field-terms = Terms
problem-required = please fill in this field
problem-bad-email = check the address, for example olena@example.com
problem-bad-phone = check the number, for example +44 20 7946 0018
problem-no-delivery = we do not deliver there yet
problem-needs-postcode = type the postcode, and we will show how it can be delivered
problem-no-payment = there is no way to pay for such an order, please contact us
problem-terms-needed = we need your agreement to continue
cart-cart-changed = Something has changed while you were checking out. Please look at the cart.
cart-quote-changed = The total has changed. Check it and press “Place the order” again.
code-other-delivery = for another way of delivery
code-free-delivery = the delivery will be free

# ---------- The order ----------
order-thanks = Thank you, we have your order
order-on-its-way = Your order is on its way
order-completed = The order is complete
order-cancelled = The order is cancelled
order-number = Order No. { $number }
order-due = To pay: { $sum }
order-due-on = Please pay by { $date }, or the order will be cancelled.
order-steps = What is happening
order-mail = We will send news about the order to { $email }.
track = Track
step-placed = The order has been placed
step-paid = We have received { $sum }
step-shipped = The order has been sent
step-cancelled = The order has been cancelled
step-late = The order has been cancelled: the payment did not come in time

# ---------- Letters ----------
mail-open = See the order
mail-placed-subject = We have your order No. { $number }
mail-placed = Order No. { $number } of { $date }. We will write when it is sent.
mail-paid-subject = Payment for order No. { $number } received
mail-paid = The order is paid in full.
mail-shipped-subject = Order No. { $number } has been sent
mail-partial = This is a part of the order. The rest will come separately.
mail-cancelled-subject = Order No. { $number } is cancelled
mail-cancelled = If this is a mistake, just reply to this letter.
mail-note-subject = About your order No. { $number }
mail-new-order-subject = New order No. { $number } for { $sum }
mail-nothing-to-pay = There is nothing to pay
mail-test-subject = Checking the mail: { $name }
mail-test = Letters from the shop arrive. Customers will get the same.
