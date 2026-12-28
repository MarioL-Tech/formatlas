#include "step_assembly.hpp"

#include <Interface_Check.hxx>
#include <Interface_CheckIterator.hxx>
#include <Interface_InterfaceModel.hxx>
#include <STEPControl_Reader.hxx>
#include <StepBasic_DocumentFile.hxx>
#include <StepBasic_ExternalSource.hxx>
#include <StepBasic_Product.hxx>
#include <StepBasic_ProductDefinition.hxx>
#include <StepBasic_ProductDefinitionFormation.hxx>
#include <StepRepr_NextAssemblyUsageOccurrence.hxx>
#include <StepVisual_Invisibility.hxx>
#include <TCollection_HAsciiString.hxx>
#include <TopoDS_Iterator.hxx>
#include <TransferBRep.hxx>
#include <Transfer_TransientProcess.hxx>
#include <XSControl_TransferReader.hxx>
#include <XSControl_WorkSession.hxx>

#include <algorithm>
#include <stdexcept>
#include <unordered_map>
#include <unordered_set>

namespace {
using Definition = Handle(StepBasic_ProductDefinition);
using Occurrence = Handle(StepRepr_NextAssemblyUsageOccurrence);
// Match src/step/components.rs. Even two 192-byte labels joined by
// " / " plus depth, triangle count and delimiters fit the 2 MiB table.
constexpr int max_nodes = 5120;
static_assert(sizeof("formatlas-components-v1\n") + max_nodes * (387 + 2 + 7 + 3) <= 2 * 1024 * 1024);

std::string label(const Handle(TCollection_HAsciiString)& value) {
    if (value.IsNull()) return {};
    std::string text(value->ToCString(), std::min(value->Length(), 192));
    for (char& ch : text) {
        if (static_cast<unsigned char>(ch) < 32 || ch == 127) ch = ' ';
    }
    return text;
}

std::string name(const Definition& product, const Occurrence& occurrence) {
    std::string part;
    if (!product->Formation().IsNull() && !product->Formation()->OfProduct().IsNull())
        part = label(product->Formation()->OfProduct()->Name());
    if (!occurrence.IsNull()) {
        const auto instance = label(occurrence->Name());
        if (!instance.empty() && instance != part)
            return part.empty() ? instance : instance + " / " + part;
    }
    return part.empty() ? "Component" : part;
}

// Use the original STEP transfer, never an XCAF import that can open other
// files. Match local placements to actual compound children, not entity order.
struct Assembly {
    Handle(Interface_InterfaceModel) model;
    std::unordered_map<const StepBasic_ProductDefinition*,
                       std::unordered_map<TopoDS_Shape, Occurrence>> children;
    std::unordered_set<const StepRepr_NextAssemblyUsageOccurrence*> visited;
    std::vector<Component> rows;

    bool visit(const TopoDS_Shape& shape, const Definition& product,
               const Occurrence& occurrence, int depth) {
        if (depth > 32 || rows.size() >= max_nodes || product.IsNull()) return false;
        const auto group = children.find(product.get());
        const bool leaf = group == children.end();
        rows.push_back({depth, name(product, occurrence), leaf ? shape : TopoDS_Shape(),
                        occurrence.IsNull() ? 0 : model->Number(occurrence)});
        if (leaf) return true;
        if (shape.ShapeType() != TopAbs_COMPOUND) return false;
        std::unordered_set<const StepRepr_NextAssemblyUsageOccurrence*> matched;
        // Local placements identify links; cumulative placements are the
        // actual world geometry used for picking and measuring occurrences.
        TopoDS_Iterator world(shape);
        for (TopoDS_Iterator it(shape, false, false); it.More(); it.Next(), world.Next()) {
            const auto found = group->second.find(it.Value());
            if (found == group->second.end()) return false;
            const auto& link = found->second;
            if (!matched.insert(link.get()).second) return false;
            visited.insert(link.get());
            if (!visit(world.Value(), link->RelatedProductDefinition(), link, depth + 1)) return false;
        }
        return matched.size() == group->second.size();
    }
};
}

bool check_step_assembly(STEPControl_Reader& reader) {
    const auto model = reader.Model();
    bool assembly = false;
    bool external = false;
    bool hidden = false;
    for (int i = 1; i <= model->NbEntities(); ++i) {
        const auto entity = model->Value(i);
        external |= entity->IsKind(STANDARD_TYPE(StepBasic_DocumentFile)) ||
                    entity->IsKind(STANDARD_TYPE(StepBasic_ExternalSource));
        hidden |= entity->IsKind(STANDARD_TYPE(StepVisual_Invisibility));
        const auto link = Occurrence::DownCast(entity);
        if (link.IsNull()) continue;
        assembly = true;
        if (model->GlobalCheck()->NbFails() || link->RelatingProductDefinition().IsNull() ||
            link->RelatedProductDefinition().IsNull())
            throw std::runtime_error("STEP assembly has unresolved references.");
    }
    if (assembly && external)
        throw std::runtime_error("External STEP assembly references are not supported.");
    if (assembly && hidden)
        throw std::runtime_error("Saved STEP assembly visibility is not supported.");
    return assembly;
}

std::vector<Component> step_components(STEPControl_Reader& reader, const TopoDS_Shape& root) {
    const auto model = reader.Model();
    const auto transfer = reader.WS()->TransferReader()->TransientProcess();
    if (!transfer->CheckList(true).IsEmpty(true))
        throw std::runtime_error("STEP assembly transfer was incomplete.");
    Assembly tree;
    tree.model = model;
    int count = 0;
    bool invalid = false;
    for (int i = 1; i <= model->NbEntities(); ++i) {
        invalid |= model->IsErrorEntity(i);
        const auto link = Occurrence::DownCast(model->Value(i));
        if (link.IsNull()) continue;
        if (++count > max_nodes) continue;
        const auto shape = TransferBRep::ShapeResult(transfer, link);
        const auto definition = TransferBRep::ShapeResult(transfer, link->RelatedProductDefinition());
        if (shape.IsNull() || definition.IsNull())
            throw std::runtime_error("STEP assembly has a missing component.");
        if (!shape.IsPartner(definition)) invalid = true;
        auto& siblings = tree.children[link->RelatingProductDefinition().get()];
        if (!siblings.emplace(shape, link).second) invalid = true;
    }
    if (invalid || count > max_nodes || reader.NbRootsForTransfer() != 1) return {};
    const auto product = Definition::DownCast(reader.RootForTransfer());
    if (product.IsNull() || !TransferBRep::ShapeResult(transfer, product).IsEqual(root) ||
        !tree.visit(root, product, {}, 0) || tree.visited.size() != static_cast<std::size_t>(count))
        return {};
    return std::move(tree.rows);
}
