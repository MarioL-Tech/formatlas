#include "step_colors.hpp"

#include <Interface_Check.hxx>
#include <Interface_InterfaceModel.hxx>
#include <STEPControl_Reader.hxx>
#include <StepGeom_Axis2Placement3d.hxx>
#include <StepShape_AdvancedBrepShapeRepresentation.hxx>
#include <StepShape_AdvancedFace.hxx>
#include <StepShape_ManifoldSolidBrep.hxx>
#include <StepVisual_ColourRgb.hxx>
#include <StepVisual_FillAreaStyle.hxx>
#include <StepVisual_FillAreaStyleColour.hxx>
#include <StepVisual_FillStyleSelect.hxx>
#include <StepVisual_Invisibility.hxx>
#include <StepVisual_MechanicalDesignGeometricPresentationRepresentation.hxx>
#include <StepVisual_OverRidingStyledItem.hxx>
#include <StepVisual_PresentationStyleAssignment.hxx>
#include <StepVisual_PresentationStyleSelect.hxx>
#include <StepVisual_StyledItem.hxx>
#include <StepVisual_StyledItemTarget.hxx>
#include <StepVisual_SurfaceSideStyle.hxx>
#include <StepVisual_SurfaceStyleElementSelect.hxx>
#include <StepVisual_SurfaceStyleFillArea.hxx>
#include <StepVisual_SurfaceStyleUsage.hxx>
#include <TopExp_Explorer.hxx>
#include <TransferBRep.hxx>
#include <Transfer_TransientProcess.hxx>
#include <XSControl_TransferReader.hxx>
#include <XSControl_WorkSession.hxx>

#include <cmath>
#include <optional>
#include <unordered_set>

namespace {
using Item = Handle(StepVisual_StyledItem);
using Override = Handle(StepVisual_OverRidingStyledItem);
using Presentation = Handle(StepVisual_MechanicalDesignGeometricPresentationRepresentation);
using Representation = Handle(StepShape_AdvancedBrepShapeRepresentation);
using Solid = Handle(StepShape_ManifoldSolidBrep);
using RGB = std::array<double, 3>;
using SolidFills = std::unordered_map<const StepShape_ManifoldSolidBrep*, RGB>;

struct Paint {
    FaceColor color;
    const StepVisual_StyledItem* owner;
};

// A single two-sided fill, not a render material, a style by context or
// an ordered set of competing colors. STEP COLOUR_RGB is already sRGB.
std::optional<RGB> fill(const Item& item) {
    if (item->NbStyles() != 1) return {};
    const auto assignment = item->StylesValue(1);
    if (assignment.IsNull() ||
        assignment->DynamicType() != STANDARD_TYPE(StepVisual_PresentationStyleAssignment) ||
        assignment->Styles().IsNull() || assignment->NbStyles() != 1) return {};
    const auto usage = assignment->StylesValue(1).SurfaceStyleUsage();
    if (usage.IsNull() || usage->Side() != StepVisual_ssBoth) return {};
    const auto side = usage->Style();
    if (side.IsNull() || side->Styles().IsNull() || side->NbStyles() != 1) return {};
    const auto style = side->StylesValue(1).SurfaceStyleFillArea();
    if (style.IsNull()) return {};
    const auto area = style->FillArea();
    if (area.IsNull() || area->FillStyles().IsNull() || area->NbFillStyles() != 1) return {};
    const auto color = area->FillStylesValue(1).FillAreaStyleColour();
    if (color.IsNull()) return {};
    const auto rgb = Handle(StepVisual_ColourRgb)::DownCast(color->FillColour());
    if (rgb.IsNull()) return {};
    RGB result{rgb->Red(), rgb->Green(), rgb->Blue()};
    for (double v : result) if (!(v >= 0 && v <= 1)) return {};
    return result;
}

FaceColor packed(const RGB& rgb) {
    FaceColor color{0, 0, 0, 255};
    for (int i = 0; i < 3; ++i)
        color[i] = static_cast<unsigned char>(std::lround(255 * rgb[i]));
    return color;
}

// Some exporters repeat the solid fill on the representation. It is
// corroboration only, never a default for other bodies or occurrences.
bool representation_fill(const Item& item, const RGB& rgb, SolidFills& expected, int& remaining) {
    const auto rep = Representation::DownCast(item->ItemAP242().Value());
    if (rep.IsNull() || rep->Items().IsNull()) return false;
    const auto before = expected.size();
    for (int i = 1; i <= rep->NbItems(); ++i) {
        const auto member = rep->ItemsValue(i);
        if (--remaining < 0 || member.IsNull()) return false;
        if (member->IsKind(STANDARD_TYPE(StepGeom_Axis2Placement3d))) continue;
        const auto solid = Solid::DownCast(member);
        if (solid.IsNull() || !expected.emplace(solid.get(), rgb).second) return false;
    }
    return expected.size() > before;
}
}

FaceColors step_colors(STEPControl_Reader& reader, const TopoDS_Shape& root) {
    // Use only the existing geometry transfer. Never resolve a reference
    // or load a second document in order to recover an appearance.
    const auto model = reader.Model();
    if (model->GlobalCheck()->NbFails()) return {};
    const auto transfer = reader.WS()->TransferReader()->TransientProcess();
    constexpr int limit = 150'000;
    int styled = 0, remaining = limit;
    std::unordered_map<const TopoDS_TShape*, Paint> faces, inherited;
    SolidFills solids, expected;
    std::unordered_set<const StepVisual_StyledItem*> seen;
    for (int i = 1; i <= model->NbEntities(); ++i) {
        const auto entity = model->Value(i);
        if (model->IsErrorEntity(i) || entity->IsKind(STANDARD_TYPE(StepVisual_Invisibility)))
            return {};
        if (entity->IsKind(STANDARD_TYPE(StepVisual_StyledItem)) && ++styled > limit) return {};
        const auto presentation = Presentation::DownCast(entity);
        if (presentation.IsNull()) continue;
        if (presentation->Items().IsNull() || presentation->ContextOfItems().IsNull()) return {};
        for (int j = 1; j <= presentation->NbItems(); ++j) {
            const auto item = Item::DownCast(presentation->ItemsValue(j));
            if (item.IsNull() || !seen.insert(item.get()).second || seen.size() > limit) return {};
            const auto color = fill(item);
            if (!color) return {};
            const bool plain = item->DynamicType() == STANDARD_TYPE(StepVisual_StyledItem);
            const auto& target = item->Item();
            if (target.IsNull()) {
                if (!plain || !representation_fill(item, *color, expected, remaining)) return {};
                continue;
            }
            const auto shape = TransferBRep::ShapeResult(transfer, target);
            if (shape.IsNull()) return {};
            if (target->IsKind(STANDARD_TYPE(StepShape_AdvancedFace)) &&
                shape.ShapeType() == TopAbs_FACE) {
                Paint paint{packed(*color), nullptr};
                if (!plain) {
                    if (item->DynamicType() != STANDARD_TYPE(StepVisual_OverRidingStyledItem))
                        return {};
                    paint.owner = Override::DownCast(item)->OverRiddenStyle().get();
                    if (!paint.owner) return {};
                }
                if (!faces.emplace(shape.TShape().get(), paint).second) return {};
            } else if (target->IsKind(STANDARD_TYPE(StepShape_ManifoldSolidBrep)) &&
                       shape.ShapeType() == TopAbs_SOLID && plain) {
                TopExp_Explorer it(shape, TopAbs_FACE);
                if (!it.More() || !solids.emplace(Solid::DownCast(target).get(), *color).second)
                    return {};
                const Paint paint{packed(*color), item.get()};
                for (; it.More(); it.Next()) {
                    if (--remaining < 0 ||
                        !inherited.emplace(it.Current().TShape().get(), paint).second) return {};
                }
            } else return {};
        }
    }
    if (styled == 0 || seen.size() != static_cast<std::size_t>(styled)) return {};
    for (const auto& [solid, rgb] : expected) {
        const auto found = solids.find(solid);
        if (found == solids.end() || found->second != rgb) return {};
    }
    // Only an explicit override of this exact owning solid wins.
    for (const auto& [key, paint] : faces) {
        const auto parent = inherited.find(key);
        const auto owner = parent == inherited.end() ? nullptr : parent->second.owner;
        if (paint.owner != owner) return {};
    }
    // Definition partners share the style across placements, but never
    // infer identity from coincident points. Discard untransferred styles.
    faces.merge(inherited);
    FaceColors matched;
    for (TopExp_Explorer it(root, TopAbs_FACE); it.More(); it.Next()) {
        const auto key = it.Current().TShape().get();
        const auto paint = faces.find(key);
        if (paint != faces.end()) matched.emplace(key, paint->second.color);
    }
    if (matched.size() != faces.size()) return {};
    return matched;
}
