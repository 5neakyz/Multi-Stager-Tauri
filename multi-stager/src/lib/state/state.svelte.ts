export class selectionState {
    private readonly storageKey = 'multi-stager-selection';
    value = $state('');

    constructor() {
        if (typeof localStorage !== 'undefined') {
            this.value = localStorage.getItem(this.storageKey) ?? '';
        }
    }

    setValue(newValue: string) {
        this.value = newValue;

        if (typeof localStorage !== 'undefined') {
            localStorage.setItem(this.storageKey, newValue);
        }
    }
}