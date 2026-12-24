/** Интерфейс телефона; ставит `src/mobile/main.ts` до первой отрисовки. */
export const device = {
  phone: false,
  /** Сохраняет файл ядра на само устройство; на компьютере этим занято ядро. */
  saveFile: null as ((path: string, name: string) => Promise<void>) | null,
  /** Открывает страницу в системном браузере; без оболочки хватает обычной ссылки. */
  openUrl: null as ((url: string) => Promise<void>) | null,
};
