# Notes page covers

Status: implemented; real desktop and Android visual acceptance remains pending. A curated image collection is planned.

A page cover is a designed pattern or an uploaded image shown as a banner above the title. Designed covers follow the active theme. Uploaded images stay unmodified and use a saved focal point.

## Designs and color

Add cover opens a picker with **Designs** and **Upload**. It reuses the search, shuffle, color control, and upload panel of the Add icon picker. Designs appear in two groups:

| Group | Designs |
| --- | --- |
| Simple | Solid, Gradient, Contours, Mosaic, Dots, Grid |
| Illustrations | Study, Finance, Nature, Studio, Mathematics, Programming, Atlas, Observatory |

Illustrations show recognizable subjects as connected scenes, not scattered icons. The subjects are learning, finance, the outdoors, creative work, mathematics, software, geography, and science. Notation and code inside them are decorative and language-independent.

A designed cover stores its design and a color. The color is Automatic, which uses the theme foreground, or one of the 32 theme palette slots shared with icons and Calendar. Colors resolve against the active theme, so a theme change updates covers, gallery cards, and history previews. Uploaded images keep their original colors. The Default color and Ask every time preferences are stored apart from the icon ones.

Designs render as static CSS and small inline SVG, without generated image files, raster thumbnails, animation, blur filters, or resize listeners, so covers stay cheap to display. Pattern density, angle, animation, secondary colors, and arbitrary color controls are out of scope.

## Selection and editing

Without a cover, Add cover appears above the title. An existing cover offers Change and, for images, Reposition. Touch layouts always show these actions, and mobile also offers them from Note actions.

- Choosing a design or uploading an image saves at once and closes the picker. There is no confirmation step.
- Dismissing the picker never reverts applied choices.
- A late file selection cannot update a different page.
- A failed save keeps the picker open with an error for retry.

Upload supports the desktop file picker, mobile file input, and paste. It accepts PNG, JPG, and WebP, and validates byte and dimension limits. Uploads are managed assets with the normal ownership and cleanup lifecycle.

Reposition lets the user move the image within the banner by pointer, touch, or arrow keys. Moves change only a local preview. Save position stores one normalized focal point. Cancel, Escape, Android Back, or leaving the page discards the draft. Notes never crops or resamples the original image bytes.

## Geometry

Banners follow the page container width, including previews and tablet layouts. Banner height is one fifth of the width, between 8rem and 15rem, and at most a quarter of the viewport height. This gives about 5:1 banners on wide layouts and deeper crops on narrow ones.

- Each renderer centers the saved focal point where possible and clamps to the image edges.
- Uploads need no specific aspect ratio. Wide sources give more crop flexibility.
- Gallery cards keep their fit preference. Focal points control filled previews, and fitted previews show the whole image.
- History previews use the same geometry.
- Titles stay below the banner.

## Persistence and transfer

Designed covers store a validated design identifier and palette choice. Image covers store a managed asset reference and an optional normalized focal point. Notes never stores user-supplied CSS or SVG.

Frontend and Rust boundaries validate design identifiers, palette bounds, finite focal coordinates, and asset references. When the frontend refuses the icon or cover of a replicated page, template, database, or history row, the row displays without it. One row thus cannot fail a workspace, search, or history read. The stored value stays until someone chooses a new one.

Duplication, templates, history, and graph export keep cover descriptors. Rendering always uses the viewer's current theme.

The `notes.external-image-references` capability turns off external image URL covers on every platform, so the picker has no URL tab. Imported external cover variants stay part of the import contract.

HTML and Markdown exports omit cover appearance and report `page_cover_omitted`, because the exporters have no theme-rendering contract. Rendering a static, theme-resolved cover into visual exports is planned.

## Planned curated collection

A planned **Collection** tab offers CC0 images chosen for flexible banner crops.

- Each entry needs a stable identifier, thumbnail, source dimensions, suggested focal point, description, and provenance and license information.
- Selected images are stored locally, so covers work offline and survive catalog changes.
- Opening Add cover never loads a remote catalog.
- A small bundled starter set is preferred. Optional downloads are a separate decision.
- The tab and catalog infrastructure are added only when actual content exists.
