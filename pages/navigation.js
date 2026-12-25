// Shared desktop and mobile navigation. No fetch or build step; works on file://.
(() => {
    const sections = [
    { title: 'Start', items: [
        { href: 'index.html', label: 'Home' },
        { href: 'getting-started.html', label: 'Getting Started' },
        { href: 'app-luma.html', label: 'app-luma workspace' },
        { href: 'sample-apps.html', label: 'Sample apps' },
        { href: 'contributing.html', label: 'Contributing' },
    ] },
    { title: 'Guides', items: [
        { href: 'architecture.html', label: 'Templating' },
        { href: 'localization.html', label: 'Localization' },
        { href: 'accessibility.html', label: 'Accessibility' },
        { href: 'motion.html', label: 'Motion' },
        { href: 'control-specialization.html', label: 'Create a control specialization' },
    ] },
    { title: 'Looks', items: [
        { href: 'looks.html', label: 'Lookless' },
        { href: 'look-sdk.html', label: 'SDK look' },
        { href: 'look-shadcn.html', label: 'Look-shadcn' },
        { href: 'look-radix.html', label: 'Look-radix', children: [{ href: 'hover-card.html', label: 'Hover Card' }, { href: 'checkbox-group.html', label: 'Checkbox Group' }] },
        { href: 'style-language.html', label: 'Style language (.lss)' },
        { href: 'create-look.html', label: 'Create your own Look' },
    ] },
    { title: 'Controls', items: [
        { href: 'controls.html', label: 'All controls' },
        { group: 'Buttons' },
        { href: 'button.html', label: 'Button' },
        { href: 'icon-button.html', label: 'Icon Button' },
        { href: 'split-button.html', label: 'Split Button' },
        { group: 'Choice' },
        { href: 'checkbox.html', label: 'Checkbox' },
        { href: 'radio-button.html', label: 'Radio Button' },
        { href: 'radio-group.html', label: 'Radio Group' },
        { href: 'segmented.html', label: 'Segmented' },
        { href: 'switch.html', label: 'Switch' },
        { href: 'toggle.html', label: 'Toggle' },
        { href: 'toolbar.html', label: 'Toolbar' },
        { href: 'control-group.html', label: 'Control Group' },
        { href: 'icon-group.html', label: 'Icon Group' },
        { group: 'Text' },
        { href: 'textfield.html', label: 'Text Field' },
        { href: 'textarea.html', label: 'Text Area' },
        { group: 'Range' },
        { href: 'slider.html', label: 'Slider' },
        { href: 'progress.html', label: 'Progress' },
        { group: 'Collections' },
        { href: 'listbox.html', label: 'List Box' },
        { href: 'table.html', label: 'Table' },
        { href: 'tree-view.html', label: 'Tree View' },
        { group: 'Selection' },
        { href: 'selector.html', label: 'Selector' },
        { href: 'combobox.html', label: 'ComboBox' },
        { href: 'autocomplete.html', label: 'Autocomplete' },
        { href: 'search-selector.html', label: 'Search Selector' },
        { href: 'selection-panel.html', label: 'Selection Panel' },
        { group: 'Navigation' },
        { href: 'accordion.html', label: 'Accordion' },
        { href: 'tabs.html', label: 'Tabs' },
        { href: 'sidebar.html', label: 'Sidebar' },
        { href: 'pager.html', label: 'Pager' },
        { href: 'stepper.html', label: 'Stepper' },
        { group: 'Overlays' },
        { href: 'popup-menu.html', label: 'Popup Menu' },
        { href: 'context-menu.html', label: 'Context Menu' },
        { href: 'popover-button.html', label: 'Popover Button' },
        { href: 'overlay-window.html', label: 'Overlay Window & Dialogs' },
        { href: 'tooltip.html', label: 'Tooltip' },
        { href: 'slide-panel.html', label: 'Slide Panel' },
        { group: 'Display' },
        { href: 'avatar.html', label: 'Avatar' },
        { href: 'badge.html', label: 'Badge' },
        { href: 'callout.html', label: 'Callout' },
        { href: 'card.html', label: 'Card' },
    ] },
    { title: 'Layout & Containers', items: [
        { href: 'layout.html', label: 'Primitives & macros' },
        { href: 'frame.html', label: 'Frame' },
        { href: 'title-bar.html', label: 'Title Bar' },
        { href: 'scroll-container.html', label: 'Scroll Container' },
        { href: 'scrollbar.html', label: 'Scrollbar' },
        { href: 'dock-splitter.html', label: 'Dock Splitter' },
        { href: 'resizable-panels.html', label: 'Resizable Panels' },
        { href: 'split-view.html', label: 'Split View' },
    ] },
    { title: 'Color controls', items: [
        { href: 'colors.html', label: 'Overview' },
        { href: 'color-slider.html', label: 'Color Slider' },
        { href: 'color-field.html', label: 'Color Field' },
        { href: 'color-ring.html', label: 'Color Ring' },
        { href: 'color-arc.html', label: 'Color Arc' },
        { href: 'color-swatch.html', label: 'Color Swatch' },
    ] },
    { title: 'Composition & helpers', items: [
        { href: 'composition.html', label: 'Overview & forms' },
        { href: 'drag-drop.html', label: 'Drag and drop' },
        { href: 'floating-menu.html', label: 'Floating Menu' },
        { href: 'popup-scroll-surface.html', label: 'Popup Scroll Surface' },
        { href: 'selector-list.html', label: 'Selector List' },
    ] },
    { title: 'Plots', items: [
        { href: 'plots.html', label: 'Getting started' },
        { href: 'plot-cartesian.html', label: 'Cartesian charts' },
        { href: 'plot-pie.html', label: 'Pie & donut' },
        { href: 'plot-radar.html', label: 'Radar charts' },
        { href: 'plot-radial.html', label: 'Radial charts' },
        { href: 'plot-styling.html', label: 'Styling' },
        { href: 'plot-interaction.html', label: 'Interaction' },
        { href: 'plot-view-state.html', label: 'View state' },
        { href: 'plot-performance.html', label: 'Performance' },
    ] },
    ];
    const currentPage = window.location.pathname.split('/').pop() || 'index.html';

    function createLink(item, className) {
        const link = document.createElement('a');
        link.setAttribute('href', item.href);
        link.textContent = item.label;
        if (className) link.className = className;
        if (item.href === currentPage) link.setAttribute('aria-current', 'page');
        return link;
    }

    // An item may list child pages, shown indented under it.
    // `{ group }` entries are headings within a section.
    function createLinks(item) {
        if (item.group) {
            const heading = document.createElement('div');
            heading.className = 'nav-group';
            heading.textContent = item.group;
            return [heading];
        }
        return [createLink(item), ...(item.children || []).map(child => createLink(child, 'nav-sub'))];
    }

    const sidebar = document.querySelector('[data-site-sidebar]');
    if (sidebar) {
        sidebar.replaceChildren(...sections.map(section => {
            const nav = document.createElement('nav');
            nav.setAttribute('aria-label', section.title);
            const label = document.createElement('div');
            label.className = 'nav-label';
            label.textContent = section.title;
            nav.append(label, ...section.items.flatMap(createLinks));
            return nav;
        }));
    }

    const mobile = document.querySelector('[data-site-mobile-nav]');
    if (mobile) {
        const details = document.createElement('details');
        details.className = 'mobile-nav';
        const summary = document.createElement('summary');
        summary.textContent = 'Documentation navigation';
        const nav = document.createElement('nav');
        nav.setAttribute('aria-label', 'Mobile navigation');
        nav.append(...sections.map(section => {
            const group = document.createElement('div');
            group.className = 'mobile-nav-group';
            const label = document.createElement('strong');
            label.textContent = section.title;
            group.append(label, ...section.items.flatMap(createLinks));
            return group;
        }));
        details.append(summary, nav);
        mobile.replaceChildren(details);
    }
})();
