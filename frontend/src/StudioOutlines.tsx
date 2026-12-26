import { Button, Switch, Tooltip } from "@heroui/react"
import { ImagePlus, ImageUp, Trash2 } from "lucide-react"
import type { Design, Target } from "./CardStudioLayout"
import { applyContour, contours, selectedContour } from "./StudioContours"
import { useSurfaceImage } from "./StudioMedia"
import { t } from "./i18n"
import "./StudioOutlines.css"

export type SurfaceAction = "outline" | "matte" | "background"
type ImageTools = {
  design: Design
  update: (design: Design) => void
  pick: (action: SurfaceAction) => void
}

export function StudioOutlines({ design, target, update, pick }: ImageTools & { target: Target }) {
  const options = contours(target, design)
  const selected = selectedContour(design, options)
  const mask = design.mask
  const src = useSurfaceImage(mask?.media, mask?.removeMatte ? "matte" : "alpha")
  return <section className="studio-image-tools" aria-label={t("形状")}>
    <div className="studio-outlines" role="group" aria-label={t("形状")}>
      {options.map(option => {
        const active = selected === option.id
        const title = t(option.title)
        const image = option.id === "image"
        const points = option.outline
        return <Tooltip key={option.id} delay={300}>
          <Button size="sm" aria-label={title} aria-pressed={active} data-contour={option.id}
            variant={active ? "secondary" : "ghost"}
            onPress={() => {
              if (image) pick("outline")
              else if (!active || option.id === "rectangle" && design.radius) update(applyContour(design, option))
            }}>
            {image ? (src ? <img alt="" src={src} /> : <ImagePlus aria-hidden size={21} />) :
              <span aria-hidden className="studio-outline-sample" style={{
                borderRadius: option.radius,
                clipPath: points && "polygon(" + points.map(([x,y]) => x + "% " + y + "%").join(", ") + ")",
              }} />}
          </Button>
          <Tooltip.Content>{title}</Tooltip.Content>
        </Tooltip>
      })}
    </div>
    <Button className="studio-image-action" size="sm" variant="secondary" onPress={() => pick("outline")}>
      <ImageUp size={15} aria-hidden />{t(mask ? "更换图片" : "选择轮廓图片")}
    </Button>
    {mask && <>
      <p>{t("保留图片的不透明区域作为卡片形状。纯色背景可尝试移除。")}</p>
      <Switch className="studio-label" isSelected={mask.removeMatte}
        onChange={on => on ? pick("matte") : update({ ...design, mask: { ...mask, removeMatte: false } })}>
        <Switch.Content className="w-full justify-between">
          <span>{t("移除纯色底")}</span><Switch.Control><Switch.Thumb /></Switch.Control>
        </Switch.Content>
      </Switch>
      <Switch className="studio-label" isSelected={mask.background}
        onChange={background => update({ ...design, mask: { ...mask, background } })}>
        <Switch.Content className="w-full justify-between">
          <span>{t("将图片用作背景")}</span><Switch.Control><Switch.Thumb /></Switch.Control>
        </Switch.Content>
      </Switch>
    </>}
  </section>
}

export function BackgroundImageTool({ design, update, pick }: ImageTools) {
  const src = useSurfaceImage(design.backgroundImage)
  const remove = t("移除背景图片")
  return <div className="studio-image-row" role="group" aria-label={t("背景图片")}>
    <Button className="studio-image-action" size="sm" variant="secondary" onPress={() => pick("background")}>
      {src ? <img alt="" src={src} /> : <ImagePlus size={15} aria-hidden />}
      {t("上传背景图片")}
    </Button>
    {design.backgroundImage && <Tooltip delay={250}>
      <Button isIconOnly size="sm" variant="ghost" aria-label={remove} onPress={() => {
        const next = { ...design }
        delete next.backgroundImage
        update(next)
      }}><Trash2 size={15} aria-hidden /></Button>
      <Tooltip.Content>{remove}</Tooltip.Content>
    </Tooltip>}
  </div>
}
