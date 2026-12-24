import type { Component } from "svelte";
import Apple from "@lucide/svelte/icons/apple";
import Armchair from "@lucide/svelte/icons/armchair";
import AudioLines from "@lucide/svelte/icons/audio-lines";
import Bath from "@lucide/svelte/icons/bath";
import Bed from "@lucide/svelte/icons/bed";
import Bike from "@lucide/svelte/icons/bike";
import BriefcaseBusiness from "@lucide/svelte/icons/briefcase-business";
import BookOpen from "@lucide/svelte/icons/book-open";
import Clapperboard from "@lucide/svelte/icons/clapperboard";
import CloudHail from "@lucide/svelte/icons/cloud-hail";
import CloudRain from "@lucide/svelte/icons/cloud-rain";
import CloudRainWind from "@lucide/svelte/icons/cloud-rain-wind";
import Coffee from "@lucide/svelte/icons/coffee";
import FileMusic from "@lucide/svelte/icons/file-music";
import Folder from "@lucide/svelte/icons/folder";
import Footprints from "@lucide/svelte/icons/footprints";
import GraduationCap from "@lucide/svelte/icons/graduation-cap";
import Heart from "@lucide/svelte/icons/heart";
import Laptop from "@lucide/svelte/icons/laptop";
import Layers from "@lucide/svelte/icons/layers";
import ListMusic from "@lucide/svelte/icons/list-music";
import Pill from "@lucide/svelte/icons/pill";
import Repeat from "@lucide/svelte/icons/repeat";
import ShoppingCart from "@lucide/svelte/icons/shopping-cart";
import Smile from "@lucide/svelte/icons/face-slightly-smiling";
import Sunrise from "@lucide/svelte/icons/sunrise";

/** Icons bundled with the app so default project, playlist, and soundscape icons never wait for the full catalog. */
export const BUNDLED_PROJECT_ICONS: Readonly<Record<string, Component>> = {
  apple: Apple,
  armchair: Armchair,
  "audio-lines": AudioLines,
  bath: Bath,
  bed: Bed,
  bike: Bike,
  "briefcase-business": BriefcaseBusiness,
  "book-open": BookOpen,
  clapperboard: Clapperboard,
  "cloud-hail": CloudHail,
  "cloud-rain": CloudRain,
  "cloud-rain-wind": CloudRainWind,
  coffee: Coffee,
  "file-music": FileMusic,
  folder: Folder,
  footprints: Footprints,
  "graduation-cap": GraduationCap,
  heart: Heart,
  laptop: Laptop,
  layers: Layers,
  "list-music": ListMusic,
  pill: Pill,
  repeat: Repeat,
  "shopping-cart": ShoppingCart,
  smile: Smile,
  sunrise: Sunrise,
};
