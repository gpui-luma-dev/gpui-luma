comp-section = التركيبات
comp-picker = منتقي الألوان
comp-hsv-plane = مستوى HSV
comp-hsv-wheel = عجلة HSV
comp-wheel-models = نماذج العجلة
comp-sv-triangle = مثلث SV
comp-split-ring = الحلقة المنقسمة
comp-harmonies = تناغمات الألوان
comp-stop-list = قائمة نقاط الألوان

comp-picker-lede = منتقٍ مكوّن من حقل التشبّع والقيمة، ومنزلق لتدرّج اللون، ومنزلق للعتامة.
comp-hsv-plane-lede = اسحب داخل المربع لضبط التشبّع والسطوع، أو اضبط تدرّج اللون والتشبّع والقيمة بالمنزلقات الثلاثة أسفله.
comp-hsv-wheel-lede = اختر تدرّج اللون من الحلقة، ثم التشبّع والسطوع من المربع داخلها.
comp-wheel-models-lede = عجلة تدرّج اللون والتشبّع نفسها مرسومة بنماذج لونية مختلفة. بدّل النموذج لمقارنة Oklch، المحصور ضمن sRGB، بنموذجي HSV وHSL.
comp-sv-triangle-lede = اختر تدرّج اللون من الحلقة، ثم التشبّع والسطوع من المثلث داخلها.
comp-split-ring-lede = اضبط تدرّج اللون من الحلقة الداخلية، والتشبّع والإضاءة من القوسين حولها.
comp-harmonies-lede = اختر لونًا أساسيًا وتناغمًا للحصول على لوحة ألوان متوافقة. تُعلِّم العجلة كل لون من ألوان اللوحة.
comp-stop-list-lede = عدّل ألوان تدرّج لوني أو لوحة ألوان. انقر عيّنة لتغيير لونها، واسحب الصفوف لإعادة ترتيبها.

comp-events = الأحداث
comp-event-log-placeholder = سيظهر سجل الأحداث هنا…
comp-picker-events = عدّل المنتقي؛ تظهر أدناه متغيرات ⁦ColorFieldEvent⁩ و⁦SliderEvent⁩.
comp-hsv-plane-events = عدّل مستوى HSV؛ تظهر أدناه متغيرات ⁦ColorFieldEvent⁩ و⁦SliderEvent⁩.
comp-hsv-wheel-events = عدّل عجلة HSV؛ تظهر أدناه متغيرات ⁦SliderEvent⁩ و⁦ColorFieldEvent⁩.
comp-wheel-models-events = عدّل العجلة أو القيمة؛ تظهر أدناه متغيرات ⁦ColorFieldEvent⁩ و⁦SliderEvent⁩.
comp-sv-triangle-events = عدّل مثلث SV؛ تظهر أدناه متغيرات ⁦SliderEvent⁩ و⁦ColorFieldEvent⁩.
comp-split-ring-events = عدّل الحلقة المنقسمة؛ تظهر أدناه متغيرات ⁦SliderEvent⁩ لتدرّج اللون والتشبّع والإضاءة.
comp-harmonies-events = عدّل عرض التناغمات؛ تظهر أدناه متغيرات ⁦ColorFieldEvent⁩ و⁦SliderEvent⁩.
comp-stop-list-events = عدّل أي قائمة أو النقطة المفردة؛ تظهر أدناه متغيرات ⁦ColorStopListEvent⁩ و⁦ColorStopEvent⁩.

comp-wheel-model = النموذج

comp-pane-gradient = نقاط التدرّج اللوني
comp-pane-gradient-note = محددة المواضع ومرتبة، من 2 إلى 8 نقاط
comp-pane-palette = لوحة الألوان
comp-pane-palette-note = بلا مواضع، كما تستخدمها نقاط الشبكة
comp-pane-template = قالب نقاط مخصص
comp-pane-template-note = صفوف مرقّمة توفّرها هذه الصفحة
comp-pane-single = ⁦ColorStop⁩ مفرد
comp-pane-single-note = نقطة واحدة بلا قائمة

comp-stops-list = نقاط الألوان
comp-stops-count = { $count ->
    [zero] لا ألوان
    [one] لون واحد
    [two] لونان
    [few] { $count } ألوان
    [many] { $count } لونًا
   *[other] { $count } لون
  }
comp-stops-reverse = عكس الترتيب
comp-stops-distribute = توزيع بالتساوي
comp-stops-add = إضافة لون
comp-stop-remove = إزالة اللون
comp-stops-reorder-rejected = لا يمكن إعادة ترتيب الألوان إلا داخل قائمتها
