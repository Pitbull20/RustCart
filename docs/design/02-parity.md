# 02. Паритет з OpenCart

Список зібрано з контролерів OpenCart 3.0.5.1 і гілки master (4.x). У лапках коду — назви з OpenCart, щоб нічого не загубити. Етап (E2–E8) — коли функція з'являється, розшифровка в [10](10-roadmap.md).

## Каталог

| OpenCart | RustCart | Етап |
|---|---|---|
| `category` | Дерево категорій, свій набір для кожного магазину, фасети | E2 |
| `product` | Товар і варіанти, масове редагування, чернетки, копіювання | E2 |
| `option` | Дві окремі речі: варіанти (розмір, колір) і модифікатори (гравіювання, файл, дата) | E2, E3 |
| `attribute`, `attribute_group` | Характеристики з типами: число з одиницею, список, дата, текст | E2 |
| `filter` | Окремої сутності немає: фільтри будуються з характеристик, варіантів, бренду й ціни | E2 |
| `manufacturer` | Бренди | E2 |
| `identifier` | Довільні коди варіанта: EAN, UPC, JAN, ISBN, MPN, власні | E2 |
| `tag` | Теги товарів | E2 |
| `related`, `compare` | Пов'язані товари (4 види), порівняння за характеристиками | E2 |
| `review`, `rating` | Відгуки з позначкою підтвердженої покупки, відповіді магазину | E4 |
| `download` | Файли, ліцензійні ключі, ліміти й строк доступу | E4 |
| `recurring`, `subscription_plan` | Плани підписок | E4 |
| `information` | Сторінки | E2 |

## Продажі

| OpenCart | RustCart | Етап |
|---|---|---|
| `cart`, `checkout`, `confirm`, `guest`, `guest_shipping`, `register`, `login`, `payment_address`, `payment_method`, `shipping_address`, `shipping_method`, `success`, `failure` | Кошик, чекаут на одній сторінці, гість або акаунт | E3 |
| `order` | Замовлення: створення й редагування з адмінки, історія, друк, об'єднані статуси оплати й доставки | E3–E4 |
| `return`, `returns`, `return_reason`, `return_status`, `return_action` | Повернення з рядками, рішенням і поверненням коштів | E4 |
| `subscription`, `subscription_status` | Підписки: пауза, зміна, повторні спроби списання | E4 |
| `voucher`, `voucher_theme` | Подарункові картки з балансом | E4 |
| `coupon` | Акції з умовами, купон — лише один зі способів їх увімкнути | E3 |
| `reward` | Бали: нарахування, оплата, згоряння | E4 |
| `credit`, `transaction` | Кредит магазину на балансі покупця | E4 |
| `handling`, `low_order_fee`, `klarna_fee` | Нарахування за правилами | E3 |
| `sub_total`, `total`, `tax`, `shipping` | Частини єдиного розрахунку ([05](05-commerce.md)) | E3 |

## Покупці й маркетинг

| OpenCart | RustCart | Етап |
|---|---|---|
| `customer`, `customer_group`, `customer_approval`, `address` | Покупці, групи, схвалення, адреси | E3 |
| `custom_field`, `address_format` | Власні поля; формат адреси за країною | E3 |
| `account`, `edit`, `password`, `forgotten`, `reset`, `authorize`, `logout`, `tracking`, `wishlist`, `newsletter`, `payment_method` | Кабінет, підтвердження пристрою, список бажань, розсилка, збережені картки | E3–E4 |
| `gdpr` | Експорт і видалення персональних даних, журнал згод | E4 |
| `marketing`, `affiliate` | Кампанії з UTM, партнери з комісією й виплатами | E4 |
| `contact` (розсилка) | Листи сегментам покупців через чергу | E4 |

## Контент і вигляд

| OpenCart | RustCart | Етап |
|---|---|---|
| `article`, `topic`, `comment`, `antispam`, `blog` | Блог, рубрики, коментарі, антиспам | E4 |
| `banner`, `carousel`, `slideshow`, `html`, `featured`, `latest`, `special`, `menu` | Блоки макета й меню | E2 |
| `bestseller` | Блок «хіти продажу»: потребує замовлень | E3 |
| `store` | Перехід між магазинами | E5 |
| `layout` | Редактор сторінок із блоків, окремо для типу сторінки або конкретного товару | E2 |
| `theme`, `template`, `sass`, `ssr` | Теми, редактор файлів з історією, без збірки SASS на сервері | E2, E5 |
| `translation`, `language` | Переклади Fluent, правки текстів з адмінки | E2 |
| `seo_url`, `seo_regex`, `sitemap` | Канонічні адреси, автоматичні 301, мапа сайту, hreflang | E2 |
| `search`, `upload`, `filemanager`, `maintenance`, `not_found` | Пошук, медіатека, режим обслуговування | E2 |

## Система

| OpenCart | RustCart | Етап |
|---|---|---|
| `setting`, `store` | Налаштування з історією, кілька магазинів | E1, E5 |
| `user`, `user_permission`, `profile`, `security` | Співробітники, ролі на дію, магазин або продавця; 2FA і passkey | E1 |
| `api` | Admin API й Storefront API з ключами та правами | E1 |
| `country`, `zone`, `geo_zone`, `location`, `currency`, `length_class`, `weight_class`, `tax_class`, `tax_rate`, `stock_status`, `order_status` | Довідники, зокрема з поштовими індексами; одиниці — лише питання показу | E1–E3 |
| `installer`, `extension`, `marketplace`, `event`, `startup`, `promotion`, `other` | Встановлення модулів з підписом і дозволами, каталог | E6, E9 |
| `modification` | **Не переносимо.** Замість патчів — точки розширення | — |
| `cron`, `task` | Планувальник і черга з історією та повторами | E1 |
| `backup`, `restore`, `upgrade`, `log`, `developer`, `notification` | Копії, оновлення з відкатом, журнали, сторінка здоров'я | E1, E5 |
| `header`, `footer`, `home`, `column_left`, `column_right`, `content_top`, `content_bottom`, `pagination`, `default` | Частини теми, слоти макета, оболонка адмінки | E1–E2 |
| `statistics`, `online`, `activity` | Лічильники, активні відвідувачі, стрічка подій | E4 |

## Звіти й панель

| OpenCart | RustCart | Етап |
|---|---|---|
| `dashboard`, `chart`, `map`, `recent`, `sale` | Панель із віджетами | E4 |
| `sale_order`, `sale_tax`, `sale_shipping`, `sale_return`, `sale_coupon`, `stock` | Продажі, податки, доставка, повернення, акції, залишки | E4 |
| `product_viewed`, `product_purchased` | Перегляди й купівлі з конверсією | E4 |
| `customer_order`, `customer_reward`, `customer_transaction`, `customer_activity`, `customer_search` | Покупці, баланси, пошукові запити, зокрема без результатів | E4 |
| `report` | Конструктор експорту в CSV і XLSX | E4 |

## Розширення з коробки

Типи розширень OpenCart (`module`, `payment`, `feed`, `fraud`, `captcha`, `analytics`, `advertise`, `install`) стали можливостями одного модуля, див. [06](06-modules.md). Окремі кнопки платіжних систем (`paypal_smart_button`, `paypal_applepay`, `paypal_googlepay`, `paypal_paylater`, `paypal_fastlane`, `amazon_login`, `amazon_pay`, `laybuy_layout`, `pilibaba_button`, `sagepay_direct_cards`, `sagepay_server_cards`) — частина відповідного платіжного модуля.

| Тип | OpenCart | RustCart | Етап |
|---|---|---|---|
| Оплата без провайдера | `bank_transfer`, `cheque`, `cod`, `free_checkout` | У ядрі | E3 |
| Оплата, перша хвиля | `paypal` (з Apple Pay, Google Pay), `liqpay` | Офіційні модулі; додаємо Stripe, якого в OpenCart з коробки немає | E3–E6 |
| Оплата, за попитом | `alipay`, `alipay_cross`, `wechat_pay`, `amazon_login_pay`, `authorizenet_aim`, `authorizenet_sim`, `klarna_invoice`, `klarna_account`, `squareup`, `worldpay`, `globalpay`, `globalpay_remote`, `opayo`, `sagepay_direct`, `sagepay_server`, `sagepay_us`, `eway`, `skrill`, `cardinity`, `cardconnect`, `bluepay_hosted`, `bluepay_redirect`, `firstdata`, `firstdata_remote`, `realex`, `realex_remote`, `twocheckout`, `nochex`, `paymate`, `paypoint`, `laybuy` | Спершу перевірити, чи сервіс живий і чи є актуальний API, тоді робити модуль | після 1.0 |
| Оплата, не переносимо | `payza`, `g2apay`, `pilibaba`, `perpetual_payments`, `securetrading_pp`, `securetrading_ws`, `web_payment_software` | Перевірити перед остаточним викресленням | — |
| Доставка проста | `flat`, `free`, `item`, `pickup`, `weight` | У ядрі: таблиці `shipping_method` і `shipping_rate` — тарифи за вагою, сумою, кількістю й зоною | E3 |
| Доставка служб | `auspost`, `ec_ship`, `fedex`, `parcelforce_48`, `royal_mail`, `usps_oauth` | Модулі; першою — Нова пошта як еталон у спайку | E0, після 1.0 |
| Фіди | `google_base`, `google_sitemap` | Google Merchant, YML, мапа сайту | E4 |
| Реклама, аналітика | `google` | GA4 і Google Ads як модулі з урахуванням згоди на cookie | E6 |
| Антифрод | `fraudlabspro`, `maxmind`, `ip`, `ddos` | Правила за IP і частотою в ядрі, сервіси — модулями | E4, E6 |
| Капча | `basic`, `google` | Проста в ядрі, reCAPTCHA й Turnstile — модулями | E3, E6 |
| Курси валют | `ecb`, `fixer` | ЄЦБ у ядрі, решта — модулями | E3 |

## Чого в OpenCart немає, а тут буде

| Функція | Етап |
|---|---|
| Залишки на кількох складах, резерв, передзамовлення з лімітом | E3 |
| Пояснення ціни: з чого склалася кожна копійка | E3 |
| Журнал дій співробітників | E1 |
| Компанії, договірні ціни, погодження замовлень, відстрочка, запит ціни | E7 |
| Продавці, комісії, розподіл замовлення, виплати | E8 |
