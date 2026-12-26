import { Button, Tooltip } from "@heroui/react"
import { PenTool } from "lucide-react"
import type { Design, Target } from "./CardStudioLayout"
import { applyContour, contours, selectedContour } from "./StudioContours"
import { t } from "./i18n"
import "./StudioOutlines.css"

export function StudioOutlines({ design, target, update }: {
  design: Design
  target: Target
  update: (design: Design) => void
}) {
  const options = contours(target, design)
  const selected = selectedContour(design, options)
  return <div className="studio-outlines" role="group" aria-label={t("形状")}>
    {options.map(option => {
      const active = selected === option.id
      const title = t(option.title)
      const custom = option.id === "custom"
      const points = custom && active ? design.outline : option.outline
      return <Tooltip key={option.id} delay={300}>
        <Button size="sm" aria-label={title} aria-pressed={active} data-contour={option.id}
          variant={active ? "secondary" : "ghost"}
          onPress={() => {
            // A hand-edited polygon is already custom. Don't replace it with the starter.
            if (!active || option.id === "rectangle" && design.radius) update(applyContour(design, option))
          }}>
          <span aria-hidden className="studio-outline-sample" style={{
            borderRadius: option.radius,
            clipPath: points && "polygon(" + points.map(([x,y]) => x + "% " + y + "%").join(", ") + ")",
          }} />
          {custom && <PenTool aria-hidden size={14} />}
        </Button>
        <Tooltip.Content>{title}</Tooltip.Content>
      </Tooltip>
    })}
  </div>
}
