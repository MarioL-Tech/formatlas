#include "step_colors.hpp"
#include "step_assembly.hpp"

#include <Interface_Check.hxx>
#include <Interface_EntityIterator.hxx>
#include <Interface_Graph.hxx>
#include <Interface_InterfaceModel.hxx>
#include <STEPControl_Reader.hxx>
#include <StepGeom_Axis2Placement3d.hxx>
#include <StepRepr_CharacterizedDefinition.hxx>
#include <StepRepr_ItemDefinedTransformation.hxx>
#include <StepRepr_NextAssemblyUsageOccurrence.hxx>
#include <StepRepr_ProductDefinitionShape.hxx>
#include <StepRepr_RepresentationContext.hxx>
#include <StepRepr_RepresentedDefinition.hxx>
#include <StepRepr_ShapeRepresentationRelationshipWithTransformation.hxx>
#include <StepShape_AdvancedBrepShapeRepresentation.hxx>
#include <StepShape_AdvancedFace.hxx>
#include <StepShape_ContextDependentShapeRepresentation.hxx>
#include <StepShape_ManifoldSolidBrep.hxx>
#include <StepShape_ShapeDefinitionRepresentation.hxx>
#include <StepVisual_ColourRgb.hxx>
#include <StepVisual_FillAreaStyle.hxx>
#include <StepVisual_FillAreaStyleColour.hxx>
#include <StepVisual_FillStyleSelect.hxx>
#include <StepVisual_Invisibility.hxx>
#include <StepVisual_MechanicalDesignGeometricPresentationRepresentation.hxx>
#include <StepVisual_OverRidingStyledItem.hxx>
#include <StepVisual_PresentationStyleAssignment.hxx>
#include <StepVisual_PresentationStyleByContext.hxx>
#include <StepVisual_PresentationStyleSelect.hxx>
#include <StepVisual_StyleContextSelect.hxx>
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
#include <unordered_map>
#include <unordered_set>

namespace {
using Item = Handle(StepVisual_StyledItem);
using Override = Handle(StepVisual_OverRidingStyledItem);
using Presentation = Handle(StepVisual_MechanicalDesignGeometricPresentationRepresentation);
using Representation = Handle(StepShape_AdvancedBrepShapeRepresentation);
using Solid = Handle(StepShape_ManifoldSolidBrep);
using Context = Handle(StepVisual_PresentationStyleByContext);
using RGB = std::array<double, 3>;
using SolidFills = std::unordered_map<const StepShape_ManifoldSolidBrep*, RGB>;

struct Paint {
    FaceColor color;
    const StepVisual_StyledItem* owner;
    bool matched = false;
};

// A single two-sided fill. Bind any placement context separately below.
// STEP COLOUR_RGB is already sRGB.
std::optional<RGB> fill(const Item& item) {
    if (item->NbStyles() != 1) return {};
    const auto assignment = item->StylesValue(1);
    if (assignment.IsNull() ||
        (assignment->DynamicType() != STANDARD_TYPE(StepVisual_PresentationStyleAssignment) &&
         assignment->DynamicType() != STANDARD_TYPE(StepVisual_PresentationStyleByContext)) ||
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

template<class T>
Handle(T) unique_user(const Interface_Graph& graph, const Handle(Standard_Transient)& entity,
                      int& remaining) {
    Handle(T) result;
    for (auto users = graph.Sharings(entity); users.More(); users.Next()) {
        if (--remaining < 0) return {};
        const auto user = Handle(T)::DownCast(users.Value());
        if (user.IsNull()) continue;
        if (!result.IsNull()) return {};
        result = user;
    }
    return result;
}

// The style names a representation of a placement, not a product. Require
// the same placement axis and child solid in the actual assembly relation.
int occurrence(STEPControl_Reader& reader, const Context& context, const Solid& solid,
               const Presentation& presentation, int& remaining) {
    const auto rep = context->StyleContext().Representation();
    if (rep.IsNull() || rep->DynamicType() != STANDARD_TYPE(StepShape_ShapeRepresentation) ||
        rep->Items().IsNull() || rep->NbItems() != 1 ||
        rep->ContextOfItems() != presentation->ContextOfItems()) return 0;
    const auto axis = rep->ItemsValue(1);
    if (axis.IsNull() || !axis->IsKind(STANDARD_TYPE(StepGeom_Axis2Placement3d))) return 0;
    const auto& graph = reader.WS()->Graph();
    const auto binding = unique_user<StepShape_ShapeDefinitionRepresentation>(graph, rep, remaining);
    if (binding.IsNull() || binding->UsedRepresentation() != rep) return 0;
    const auto placement = Handle(StepRepr_ProductDefinitionShape)::DownCast(
        binding->Definition().Value());
    if (placement.IsNull()) return 0;
    const auto link = Handle(StepRepr_NextAssemblyUsageOccurrence)::DownCast(
        placement->Definition().Value());
    if (link.IsNull() || unique_user<StepRepr_ProductDefinitionShape>(
            graph, link, remaining) != placement) return 0;
    const auto relation = unique_user<StepShape_ContextDependentShapeRepresentation>(
        graph, placement, remaining);
    if (relation.IsNull() || relation->RepresentedProductRelation() != placement) return 0;
    const auto transform = Handle(StepRepr_ShapeRepresentationRelationshipWithTransformation)
        ::DownCast(relation->RepresentationRelation());
    if (transform.IsNull()) return 0;
    const auto move = transform->TransformationOperator().ItemDefinedTransformation();
    const auto child = Representation::DownCast(transform->Rep1());
    if (move.IsNull() || move->TransformItem1().IsNull() ||
        !move->TransformItem1()->IsKind(STANDARD_TYPE(StepGeom_Axis2Placement3d)) ||
        move->TransformItem2() != axis || child.IsNull() ||
        child->ContextOfItems() != rep->ContextOfItems() || child->Items().IsNull() ||
        child->NbItems() != 2 || child->ItemsValue(1) != move->TransformItem1() ||
        child->ItemsValue(2) != solid) return 0;
    return reader.Model()->Number(link);
}

struct Instance {
    RGB rgb;
    TopoDS_Shape solid;
    const StepVisual_StyledItem* parent;
};
}

FaceColors step_colors(STEPControl_Reader& reader, const TopoDS_Shape& root,
                       const std::vector<Component>& components) {
    // Use only the existing geometry transfer. Never resolve a reference
    // or load a second document in order to recover an appearance.
    const auto model = reader.Model();
    if (model->GlobalCheck()->NbFails()) return {};
    const auto transfer = reader.WS()->TransferReader()->TransientProcess();
    constexpr int limit = 150'000;
    int styled = 0, remaining = limit;
    std::unordered_map<const TopoDS_TShape*, Paint> faces, inherited;
    std::unordered_map<int, Instance> instances;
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
            const auto context = Context::DownCast(item->StylesValue(1));
            const auto& target = item->Item();
            if (target.IsNull()) {
                if (!plain || !context.IsNull() ||
                    !representation_fill(item, *color, expected, remaining)) return {};
                continue;
            }
            const auto shape = TransferBRep::ShapeResult(transfer, target);
            if (shape.IsNull()) return {};
            const StepVisual_StyledItem* parent = nullptr;
            if (!plain) {
                if (item->DynamicType() != STANDARD_TYPE(StepVisual_OverRidingStyledItem))
                    return {};
                parent = Override::DownCast(item)->OverRiddenStyle().get();
                if (!parent) return {};
            }
            if (!context.IsNull()) {
                const auto solid = Solid::DownCast(target);
                if (components.empty() || solid.IsNull() || shape.ShapeType() != TopAbs_SOLID)
                    return {};
                const int id = occurrence(reader, context, solid, presentation, remaining);
                if (!id) return {};
                // Some writers emit the same assignment twice. Compare the
                // original channels before rounding to display precision.
                const auto [it, added] = instances.emplace(id, Instance{*color, shape, parent});
                const auto& old = it->second;
                if (!added && (old.rgb != *color || !old.solid.IsSame(shape) ||
                               old.parent != parent)) return {};
            } else if (target->IsKind(STANDARD_TYPE(StepShape_AdvancedFace)) &&
                       shape.ShapeType() == TopAbs_FACE) {
                const Paint paint{packed(*color), parent};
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
    // Resolve in the exact traversal order used by the mesh writer. One
    // local link can occur under several placements of a subassembly.
    FaceColors colors;
    std::unordered_set<int> applied;
    std::size_t unmatched = faces.size() + inherited.size();
    TopExp_Explorer world(root, TopAbs_FACE);
    auto append = [&](const TopoDS_Shape& shape, int link) {
        const auto instance = instances.find(link);
        if (instance != instances.end()) {
            if (!shape.IsPartner(instance->second.solid)) return false;
            applied.insert(link);
        }
        for (TopExp_Explorer it(shape, TopAbs_FACE); it.More(); it.Next(), world.Next()) {
            if (!world.More() || !world.Current().IsEqual(it.Current()) ||
                colors.size() >= 3'000'000) return false;
            const auto key = it.Current().TShape().get();
            const auto face = faces.find(key), body = inherited.find(key);
            FaceColor color{};
            auto apply = [&](Paint& paint) {
                if (!paint.matched) --unmatched;
                paint.matched = true;
                color = paint.color;
            };
            if (body != inherited.end()) apply(body->second);
            if (instance != instances.end()) {
                const auto owner = body == inherited.end() ? nullptr : body->second.owner;
                if (instance->second.parent != owner) return false;
                color = packed(instance->second.rgb);
            }
            if (face != faces.end()) apply(face->second);
            colors.push_back(color);
        }
        return true;
    };
    if (instances.empty()) {
        if (!append(root, 0)) return {};
    } else {
        for (const auto& row : components)
            if (!row.leaf.IsNull() && !append(row.leaf, row.step_link)) return {};
    }
    if (world.More() || unmatched || applied.size() != instances.size()) return {};
    return colors;
}
