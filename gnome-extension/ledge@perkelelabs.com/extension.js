import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

export default class LedgeExtension extends Extension {
    enable() {
        this._epoch = (this._epoch ?? 0) + 1;
        const epoch = this._epoch;
        import(`./impl.js?v=${Date.now()}_${epoch}`).then(mod => {
            if (this._epoch !== epoch)
                return;
            this._impl = new mod.LedgeImpl(this);
            this._impl.enable();
        }).catch(err => {
            console.error('[ledge] failed to load impl.js:', err);
        });
    }

    disable() {
        this._epoch = (this._epoch ?? 0) + 1;
        if (this._impl) {
            this._impl.disable();
            this._impl = null;
        }
    }
}
