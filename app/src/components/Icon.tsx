// A single-color SVG of app/assets/icons, drawn in the color its `tint-*` class names.
import { Image, type ImageAsset } from "nsh";

export function Icon(props: { src: ImageAsset; size?: number; class?: string }) {
  const size = () => props.size ?? 24;
  return <Image src={props.src} class={props.class ?? "tint-foreground"} style={{ width: size(), height: size() }} />;
}
