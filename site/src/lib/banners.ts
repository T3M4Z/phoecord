// Copy of the /banners page.
import type { Lang } from "../i18n";

interface Copy {
  title: string;
  /** Title of the browser tab and of a search result. */
  head: string;
  lead: string;
  button: string;
  /** The switch between the two kinds. */
  kinds: string;
  banners: string;
  profiles: string;
  /** What a picture shows, before its number. */
  banner: string;
  profile: string;
  empty: string;
  rights: string;
  takeDown: string;
}

export const banners: Record<Lang, Copy> = {
  en: {
    title: "Banners",
    head: "Profile banners without Nitro",
    lead: "Press a picture, then **Use this banner** or **Use this background** in Discord, or write its number in **Set my banner**. PhoeCord users see it.",
    button: "Open our Discord server",
    kinds: "Kind of picture",
    banners: "Banners",
    profiles: "Profile backgrounds",
    banner: "Banner",
    profile: "Profile background",
    empty: "No pictures here yet. Yours can be the first: send it in #banners on our Discord server.",
    rights: "The pictures belong to the people who sent them in. Is one of them yours, or should it not be here?",
    takeDown: "Ask us on our Discord server to take it down",
  },
  ru: {
    title: "Баннеры",
    head: "Баннеры профиля без Nitro",
    lead: "Нажмите на картинку, потом **Use this banner** или **Use this background** в Discord, или впишите её номер в **Set my banner**. Её видят пользователи PhoeCord.",
    button: "Открыть наш сервер Discord",
    kinds: "Вид картинки",
    banners: "Баннеры",
    profiles: "Фоны профиля",
    banner: "Баннер",
    profile: "Фон профиля",
    empty: "Здесь пока нет картинок. Ваша может быть первой: отправьте её в #banners на нашем сервере Discord.",
    rights: "Картинки принадлежат тем, кто их прислал. Одна из них ваша или ей здесь не место?",
    takeDown: "Напишите на нашем сервере Discord, и мы её уберём",
  },
  tr: {
    title: "Afişler",
    head: "Nitro olmadan profil afişleri",
    lead: "Bir resme bas, sonra Discord'da **Use this banner** ya da **Use this background** düğmesine bas veya numarasını **Set my banner** formuna yaz. Onu PhoeCord kullanıcıları görür.",
    button: "Discord sunucumuzu aç",
    kinds: "Resim türü",
    banners: "Afişler",
    profiles: "Profil arka planları",
    banner: "Afiş",
    profile: "Profil arka planı",
    empty: "Burada henüz resim yok. İlki seninki olabilir: Discord sunucumuzda #banners kanalına gönder.",
    rights: "Resimler onları gönderenlere aittir. Biri sana mı ait, ya da burada olmaması mı gerekiyor?",
    takeDown: "Discord sunucumuzdan kaldırılmasını iste",
  },
};
