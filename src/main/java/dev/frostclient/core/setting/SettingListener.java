package dev.frostclient.core.setting;

/** Called after a setting's value actually changed. */
@FunctionalInterface
public interface SettingListener<T> {
	void onChanged(Setting<T> setting, T oldValue, T newValue);
}
