export interface RichRun {
  text: string;
  style: {
    link?: number;
    bold: boolean;
    italic: boolean;
    underline: boolean;
    strike: boolean;
    color: number | null;
    size: number | null;
  };
}
export type RichBlock =
  | { kind: 'text'; text: string }
  | { kind: 'styled'; runs: RichRun[] }
  | { kind: 'table'; rows: RichRun[][][] }
  | { kind: 'image'; src: string | null; message: string | null };
export interface RichPreview {
  links?: string[];
  blocks: RichBlock[];
  truncated: boolean;
  linked_images: boolean;
}
