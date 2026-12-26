import GLib from 'gi://GLib';

export const fakeItems = () => [
    {kind: 'text', text: 'Latest copy: press Enter to paste it', rich: true},
    {kind: 'text', text: 'function greet(name) {\n    if (!name)\n        return null;\n\treturn `Hello ${name}`;\n}'},
    {kind: 'text', text: 'مرحبا بالعالم، هذا نص عربي طويل للتأكد من أن المحاذاة تبدأ من اليمين وأن النص يلتف على أكثر من سطر ثم ينتهي بعلامة الحذف عندما يتجاوز ثلاثة أسطر كاملة داخل البطاقة الواحدة'},
    {kind: 'text', text: 'https://gjs.guide/extensions/', pinned: true},
    {kind: 'text', text: 'النسخة 2.0 من Vstack تعمل على GNOME 50'},
    {kind: 'image', text: 'Image, 1920 × 1080'},
    {kind: 'file', text: 'تقرير Q4 final.pdf'},
    {kind: 'text', text: 'A long paragraph that has to wrap. Vstack keeps the latest copies one shortcut away, shows at most three lines of each one, and ends the preview with an ellipsis when there is more text than the card can hold.', rich: true},
    {kind: 'text', text: 'Emoji 🎉 and symbols → ✓ ©'},
    {kind: 'text', text: 'Last item'},
].map(item => ({rich: false, pinned: false, ...item,
    // Copies with the same contents would count as one when a removal is undone.
    formats: new Map([['text/plain;charset=utf-8', new GLib.Bytes(new TextEncoder().encode(item.text))]])}));
