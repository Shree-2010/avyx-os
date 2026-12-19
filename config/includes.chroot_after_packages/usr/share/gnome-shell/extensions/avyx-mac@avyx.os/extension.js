// AVYX Mac behaviour for GNOME Shell 48: three small changes that make the top bar behave like a Mac's.
//   1. GNOME opens the Overview after sign-in; here the desktop is shown instead.
//   2. The name of the active app is shown in the top bar, next to the AVYX button.
//   3. The clock sits on the right, after the status icons.
import Clutter from 'gi://Clutter';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';
import St from 'gi://St';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';

export default class AvyxMac extends Extension {
    enable() {
        this._startupId = 0;
        this._hadOverview = null;
        try {
            if (Main.layoutManager._startingUp) {
                this._hadOverview = Main.sessionMode.hasOverview;
                Main.sessionMode.hasOverview = false;
                this._startupId = Main.layoutManager.connect('startup-complete', () => {
                    Main.sessionMode.hasOverview = true;
                    if (Main.overview.visible)
                        Main.overview.hide();
                });
            }
        } catch (e) {
            console.error(`avyx-mac: overview: ${e}`);
        }

        try {
            this._tracker = Shell.WindowTracker.get_default();
            this._label = new St.Label({
                text: '',
                y_align: Clutter.ActorAlign.CENTER,
                style: 'font-weight: 700; padding: 0 10px;',
            });
            Main.panel._leftBox.insert_child_at_index(this._label, 1);
            this._focusId = this._tracker.connect('notify::focus-app', () => this._updateName());
            this._updateName();
        } catch (e) {
            console.error(`avyx-mac: app name: ${e}`);
        }

        try {
            const dm = Main.panel.statusArea.dateMenu;
            this._clock = dm.container;
            this._clockParent = this._clock.get_parent();
            if (this._clockParent && this._clockParent !== Main.panel._rightBox) {
                this._clockParent.remove_child(this._clock);
                Main.panel._rightBox.add_child(this._clock);
            } else {
                this._clock = null;
            }
        } catch (e) {
            console.error(`avyx-mac: clock: ${e}`);
        }
    }

    _updateName() {
        const app = this._tracker?.focus_app;
        this._label.text = app ? app.get_name() : '';
        this._label.visible = !!app;
    }

    disable() {
        if (this._startupId) {
            Main.layoutManager.disconnect(this._startupId);
            this._startupId = 0;
        }
        if (this._hadOverview !== null)
            Main.sessionMode.hasOverview = this._hadOverview;
        if (this._focusId) {
            this._tracker.disconnect(this._focusId);
            this._focusId = 0;
        }
        this._label?.destroy();
        this._label = null;
        if (this._clock && this._clockParent) {
            try {
                Main.panel._rightBox.remove_child(this._clock);
                this._clockParent.add_child(this._clock);
            } catch (e) {
                console.error(`avyx-mac: restore clock: ${e}`);
            }
        }
        this._clock = null;
        this._clockParent = null;
        this._tracker = null;
    }
}
