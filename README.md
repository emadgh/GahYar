# گاه‌یار (GahYar) — تقویم فارسی ویندوز | Persian Calendar for Windows

<p align="center">
  <img src="icon/icon.png" width="180" alt="نشان گاه‌یار GahYar، تقویم فارسی ویندوز">
</p>

**گاه‌یار (GahYar)** یک **تقویم فارسی و شمسی برای ویندوز ۱۰ و ۱۱** است که کنار ساعت ویندوز، در ناحیهٔ اعلان‌ها (System Tray)، قرار می‌گیرد. تاریخ شمسی (جلالی)، میلادی و قمری، مناسبت‌ها و تعطیلات رسمی ایران را در یک رابط فارسی نمایش می‌دهد. برنامه رایگان، متن‌باز و قابل‌حمل است و با Rust و Win32 ساخته شده است.

**GahYar is a free, open-source Persian calendar for Windows 10 and Windows 11.** This lightweight native Windows desktop app lives in the system tray and displays Jalali (Shamsi / Solar Hijri), Gregorian and Hijri dates, Iranian holidays and daily events. Download the portable `GahYar.exe` from GitHub Releases; no installation is required.

<p align="center">
  <a href="https://github.com/emadgh/GahYar/releases/latest">دانلود آخرین نسخه · Download for Windows</a>
  · <a href="#english">English overview</a>
  · <a href="https://github.com/emadgh/GahYar/issues">گزارش مشکل · Report an issue</a>
</p>

## نمای برنامه

<p align="center">
  <img src="screenshot.jpg" width="100%" alt="گاه‌یار GahYar Persian Calendar for Windows — تقویم شمسی، میلادی و قمری با تم روشن، تیره و تنظیمات فارسی">
</p>

## دریافت برنامه

آخرین نسخه `GahYar.exe` را از صفحه [Releases](https://github.com/emadgh/GahYar/releases/latest) دریافت کنید. برنامه قابل‌حمل است و نیازی به نصب ندارد.

## امکانات

- رابط کاملاً راست‌چین با تقویم شمسی، میلادی و قمری
- چیدمان راست‌به‌چپ تقویم به‌صورت پیش‌فرض، با امکان تغییر از تنظیمات
- انتخاب تقویم اصلی و نمایش تقویم‌های جانبی
- مناسبت‌ها و تعطیلات رسمی آفلاین سال ۱۴۰۵
- پوسته روشن و تیره و مقیاس رابط از ۸۰ تا ۱۲۵ درصد
- کالرپیکرهای بومی Windows برای رنگ اصلی و رنگ تأکیدی، همراه با نمونه و کد رنگ در دستهٔ «ظاهر برنامه»
- تنظیمات دسته‌بندی‌شده با فهرست کناری و انتخاب‌های متنی برای پوسته، تقویم و ارقام فارسی/انگلیسی
- کپی تاریخ هر روز با دابل‌کلیک
- نمایش اختیاری روز هفته و تاریخ کامل امروز در Tooltip آیکن
- اعلان‌های جدا برای مناسبت‌های رسمی و رویدادهای شخصی هنگام اجرا، با امکان انتخاب اعلان گاه‌یار یا ویندوز
- اعلان تغییرات نسخه پس از بروزرسانی برنامه
- اجرای خودکار همراه Windows
- نصب اختیاری در Program Files و حذف برنامه از داخل تنظیمات، با پنجره‌های تأیید هماهنگ با تم گاه‌یار
- اگر نسخهٔ قابل‌حمل از مسیر دیگری اجرا شود، گزینهٔ نصب به «بروزرسانی نسخهٔ نصب‌شده» تبدیل می‌شود و فایل فعلی را جایگزین می‌کند
- اجرای تک‌نسخه‌ای؛ اجرای دوباره، تقویم موجود را نمایش می‌دهد
- بررسی نسخه جدید از GitHub هنگام اجرا و سپس هر ۶ ساعت
- بروزرسانی کاملاً خودکار و بی‌صدا با امکان غیرفعال‌سازی
- بررسی دستی بروزرسانی از پنجره درباره و منوی راست‌کلیک System Tray
- نمایش مناسبت روز هنگام نگه‌داشتن نشانگر موس روی آن
- امکان نمایش شمارهٔ روز تقویم اصلی با ارقام فارسی یا انگلیسی روی آیکن System Tray، رنگ متن مستقل سفید/مشکی و زمینهٔ شفاف یا رنگ تأکیدی (Accent)
- نمایش تاریخ کامل تقویم اصلی در بالای برنامه
- حالت نمایش روزانهٔ کوچک بدون جدول تقویم، با رفتن روزبه‌روز و نمایش مناسبت‌های همان روز
- فونت Vazirmatn تعبیه‌شده در فایل اجرایی؛ بدون نیاز به نصب فونت
- نمایش نام سازنده و نسخه برنامه با لینک وب‌سایت و مخزن GitHub

## گاه‌یار چه کاری انجام می‌دهد؟

اگر به دنبال تقویم شمسی کنار ساعت ویندوز، تقویم جلالی برای دسکتاپ یا نمایش مناسبت‌های ایران بدون باز کردن مرورگر هستید، گاه‌یار تاریخ‌ها و رویدادها را از آیکن کنار ساعت در دسترس قرار می‌دهد. تقویم اصلی را می‌توانید از میان شمسی، میلادی و قمری انتخاب کنید و تاریخ‌های دیگر را هم‌زمان ببینید.

دادهٔ مناسبت‌های همراه این نسخه مربوط به **سال ۱۴۰۵** است؛ نمایش رویدادها به همان مجموعه‌داده وابسته است. استفاده از تقویم و مناسبت‌های تعبیه‌شده به اینترنت نیاز ندارد؛ دریافت بروزرسانی از GitHub به اینترنت نیاز دارد.

## استفاده

با کلیک روی آیکن گاه‌یار کنار ساعت، تقویم نمایش یا مخفی می‌شود. برای کپی یک تاریخ روی روز موردنظر دابل‌کلیک کنید. تنظیمات پوسته، اندازه، تقویم‌های جانبی، مناسبت‌ها، Tooltip و اجرای خودکار از داخل برنامه قابل تغییر است.

تنظیمات در پنجره‌ای جدا با تراز عمودی وسط در کنار تقویم باز می‌شود. دسته‌های ظاهر، تقویم و مناسبت‌ها، آیکون کنار ساعت، رفتار و مدیریت برنامه از فهرست سمت راست قابل انتخاب‌اند. تغییرات بلافاصله روی تقویم اعمال و ذخیره می‌شوند. در صفحه‌های باریک، مقیاس پنجرهٔ تنظیمات برای جا گرفتن کنار تقویم کاهش می‌یابد؛ در نمایشگرهای کوتاه اسکرول در دسترس است. با Tab میان کنترل‌ها حرکت کنید و با Enter یا Space انتخاب کنید.

در «ظاهر برنامه»، روی نمونهٔ رنگ اصلی یا تأکیدی کلیک کنید. کالرپیکر با همان تم، فونت Vazirmatn، راست‌چین و مقیاس مؤثر پنجرهٔ تنظیمات باز می‌شود. هنگام جابه‌جایی انتخابگر، رنگ به‌صورت زنده روی خود گاه‌یار پیش‌نمایش داده می‌شود؛ فقط با «تأیید» ذخیره می‌شود و «انصراف»، Escape یا بستن بدون تأیید، رنگ قبلی را برمی‌گرداند. تغییر پوسته به روشن یا تیره، رنگ‌های پیش‌فرض همان پوسته را فعال می‌کند. انتخاب مجدد پوستهٔ فعلی رنگ سفارشی را حفظ می‌کند؛ «بازگردانی رنگ‌ها» فقط رنگ‌ها را بازنشانی می‌کند. بازنشانی همهٔ تنظیمات در «مدیریت برنامه» پس از تأیید انجام می‌شود.

نسخهٔ قابل‌حمل را می‌توانید مستقیماً اجرا کنید یا از داخل تنظیمات در Program Files نصب کنید. نصب و حذف هر دو پس از تأیید کاربر و با درخواست دسترسی مدیر انجام می‌شوند.

در بخش «اعلان‌ها» می‌توانید خلاصهٔ رویدادهای امروز را روشن یا خاموش کنید، بین اعلان گاه‌یار و ویندوز انتخاب کنید و چیدمان «کناری» (پیش‌فرض) یا «نواری» را برگزینید. دو چیدمان از رنگ‌های پوستهٔ فعال استفاده می‌کنند. مدت پیش‌فرض اعلان‌های عمومی گاه‌یار ۱۲ ثانیه است و مدت نمایش از همان بخش تغییر می‌کند. کارت‌های رویداد شخصی در پشتهٔ اعلان‌ها حاشیهٔ زرد دارند و به‌طور پیش‌فرض تا بستن دستی باقی می‌مانند. می‌توانید برای آن‌ها هم مدت نمایش تعیین کنید. زمان کارت‌های موقت هنگام مکث ماوس روی آن‌ها متوقف می‌شود. مدت و ظاهر اعلان‌های بومی ویندوز را خود ویندوز کنترل می‌کند. وقتی ماوس روی کارت نیست، هر ۱۰ ثانیه حرکت کوتاهی دارد. با کلیک روی کارت، اطلاعات رویدادها و دکمهٔ ویرایش در پنجره‌ای جدا باز می‌شوند. در اعلان تغییرات نسخه می‌توانید متن کامل را باز کنید.

### رویدادهای شخصی

یک روز را در تقویم انتخاب کنید و «افزودن رویداد» را بزنید. تاریخ از همان روز گرفته می‌شود. ساعت و دقیقهٔ یادآوری را در انتخابگر ساعت تنظیم کنید. یادآوری رویداد جدید به‌طور پیش‌فرض روی ۰۸:۰۰ است و می‌توانید آن را در همان فرم خاموش کنید. اگر گاه‌یار هنگام یادآوری در حال اجرا باشد، اعلان در ساعت محلی ویندوز و برای هر تکرار نمایش داده می‌شود. اگر برنامه بعد از موعد باز شود، اعلان شخصی یادآوری‌های ازدست‌رفته را با ساعت هر نوبت نشان می‌دهد. گاه‌یار فاصلهٔ بین اجراها را تا ۳۰ روز بررسی می‌کند. یادآوری‌های ازدست‌رفته پس از تحویل اعلان یا مشاهده به بخش «گذشته» در «رویدادهای من» منتقل می‌شوند. وضعیت هر نوبت جداگانه ذخیره می‌شود و نوبت‌های بعدی رویداد تکرارشونده همچنان یادآوری می‌شوند. رویداد می‌تواند بدون تکرار یا روزانه، هفتگی، ماهانه و سالانه باشد. تکرار ماهانه و سالانه از تقویم انتخاب‌شده در خود رویداد پیروی می‌کند. در ماه‌های کوتاه‌تر، تکرار در آخرین روز آن ماه ثبت می‌شود. اگر ساعت یادآوری امروز گذشته باشد، رویداد تکرارشونده از نوبت بعدی یادآوری می‌شود و رویداد یک‌باره ذخیره نمی‌شود. فرم رویداد تکرارشونده، تاریخ و فاصله تا نوبت بعدی را نشان می‌دهد. نقطهٔ زرد روی تاریخ شروع و نوبت‌های پیش روی رویداد شخصی ظاهر می‌شود. نوبت‌های گذشته خاکستری می‌شوند؛ نوبت بعدی رویداد تکرارشونده همچنان زرد است. در روزهای دارای مناسبت، هر دو نقطه نمایش داده می‌شوند. رویدادهای شخصی در فهرست پایین تقویم اول می‌آیند. روی سطر یک رویداد کلیک کنید تا فهرست همهٔ رویدادهای همان روز، همراه با جزئیات مورد انتخاب‌شده، باز شود. در «تقویم و مناسبت‌ها» می‌توانید نمایش مناسبت‌های رسمی را خاموش کنید.

پس از ثبت اولین رویداد، آیکون فهرست کنار تنظیمات ظاهر می‌شود. در «رویدادهای من» می‌توانید عنوان و توضیحات را جست‌وجو کنید، بر اساس تکرار فیلتر کنید، فهرست را مرتب کنید و رویدادها را ویرایش یا حذف کنید. در فرم ویرایش، تاریخ‌پیکر با تقویم اصلی برنامه باز می‌شود. تغییر تاریخ، مبنای تقویم تکرار رویداد را حفظ می‌کند. همهٔ رویدادهای شخصی در `%LOCALAPPDATA%/GahYar/personal-events.json` روی همین رایانه ذخیره می‌شوند. برای پشتیبان‌گیری می‌توانید از این فایل کپی بگیرید.

فایل مناسبت‌ها داخل فایل اجرایی قرار دارد. برای جایگزینی داده‌ها می‌توانید فایل `iran-calendar-events-1405.json` را کنار `GahYar.exe` قرار دهید.

## ساخت از سورس

### پیش‌نیازها

- Windows 10 یا Windows 11
- Rust stable با target مربوط به MSVC
- Windows SDK شامل `rc.exe`

فونت Vazirmatn نسخه `v33.003` همراه با مجوز OFL در پوشه `fonts` قرار دارد و هنگام build داخل فایل اجرایی تعبیه می‌شود.

```powershell
rustup target add x86_64-pc-windows-msvc
cargo test --target x86_64-pc-windows-msvc
cargo build --release --target x86_64-pc-windows-msvc
```

فایل خروجی در مسیر زیر ساخته می‌شود:

```text
target\x86_64-pc-windows-msvc\release\GahYar.exe
```

<a id="english"></a>

## English — GahYar Persian Calendar for Windows

GahYar (گاه‌یار, also written گاه یار) is a native **Windows Persian / Jalali calendar** built with **Rust and Win32**. It provides a quick calendar popup from the Windows notification area, next to the clock, with a Persian right-to-left interface and an embedded Vazirmatn font.

### Download and run

1. Open [the latest GitHub release](https://github.com/emadgh/GahYar/releases/latest).
2. Download `GahYar.exe` from **Assets** and run it on Windows 10 or Windows 11 (x64).
3. Click the system tray icon to open the calendar; right-click it for the application menu.

GahYar is portable. You can optionally install it in Program Files from its settings. To use a newly downloaded executable, exit the running instance from the tray menu first; launching a second instance activates the existing one.

### Features

- Jalali / Shamsi (Solar Hijri), Gregorian and Hijri calendars, with a selectable main calendar and secondary date displays.
- Offline Iranian holidays and events supplied for the Persian year **1405**.
- Local personal events with titles, notes, recurring schedules, search, filtering and editing.
- Daily notifications delivered through GahYar or Windows, with personal events and calendar occasions shown separately.
- A one-time release-notes notification after an update; click it to read the full changelog.
- A tray day-number icon that follows the main calendar and refreshes when the date changes.
- Light and dark themes, custom colors with live preview, and adjustable interface scale.
- Event previews on mouse hover, with an outline identifying the hovered day.
- Double-click a day to copy its date; compact daily view and optional startup with Windows.
- Automatic and manual update checks through GitHub Releases.
- Content-sized message windows with scrolling for long text.

The calendar and bundled event data work offline. Update checks and downloads require an internet connection. The interface is primarily in Persian; English calendar names and optional English tray digits are available.

### Build from source

On Windows, install stable Rust with the MSVC toolchain, Visual Studio C++ build tools and the Windows SDK (including `rc.exe`), then run:

```powershell
git clone https://github.com/emadgh/GahYar.git
cd GahYar
rustup target add x86_64-pc-windows-msvc
cargo test --target x86_64-pc-windows-msvc
cargo build --release --target x86_64-pc-windows-msvc
```

The executable is written to `target\x86_64-pc-windows-msvc\release\GahYar.exe`. The Vazirmatn font is bundled under its OFL license in `fonts`; application source code is licensed under [MIT](LICENSE).

### Support and author

Report bugs and suggest features through [GitHub Issues](https://github.com/emadgh/GahYar/issues). Created by [Emad Ghasemi (عماد قاسمی)](https://emadghasemi.ir).

## سازنده

نوشته شده توسط [عماد قاسمی](https://emadghasemi.ir)

## مجوز

این پروژه با مجوز [MIT](LICENSE) منتشر شده است.
