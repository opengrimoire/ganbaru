import { messagesFor } from "./messages.js";
import { YOUTUBE_ACCESS } from "./youtube-access.js";

const messages = messagesFor(navigator.language);
const allow = document.getElementById("allow");

document.documentElement.lang = messages.locale;
document.getElementById("title").textContent = messages.youtubeAccessTitle;
document.getElementById("copy").textContent = messages.youtubeAccessText;
allow.textContent = messages.allowYouTube;
// The worker closes this page once the browser grants the access.
allow.addEventListener("click", () => {
  chrome.permissions.request(YOUTUBE_ACCESS).catch((error) => {
    console.warn("Ganbaru YouTube access:", error);
  });
});
document.getElementById("page").classList.add("ready");
