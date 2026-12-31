# Experimental SOLIDWORKS previews

## Saved assembly structure

Open a supported `.sldasm` to browse the last saved configuration.
In **Structure**, **Tree** lists occurrences, including repeated parts and subassemblies.
Use **−** and **+** to fold or expand each copy of a subassembly separately.
Search by instance name or filename. When present, **Hidden** and
**Suppressed** filter the saved references. Counts cover the whole tree
and can overlap. Filters work together with search and keep the parents of
matches in view. **Prev** and **Next** cycle through direct matches,
including matching subassemblies. The counter skips parents shown only
for context. Clearing both search and status filters restores the
previous folds.

Select a row to see its instance name, referenced filename, configuration
and saved flags. Hover over the selected name for its path. **Parent**
selects the containing subassembly, not another copy with the same name.
Each subassembly shows its saved part reference count across all levels,
including folded and filtered rows. Nested assemblies don't count as parts.
Hidden rows are dimmed and suppressed rows struck through.
If a flag comes from an ancestor, the details identify the nearest
one that sets it. For example, **Hidden by row #12** means you can
enter **#12** in Tree to inspect that exact subassembly copy.
These flags describe the saved references, not display-state overrides
or a bill of materials. Folding or filtering never changes 3D visibility.

Choose **Parts** to count copies across the entire saved tree, even
when the file has no 3D preview. Each row represents one saved part
model and its configuration. Equal filenames alone never combine rows.
Subassemblies contribute their children, not an extra part. The most
frequent parts appear first. Totals include hidden, suppressed, virtual
and BOM-excluded references. They are **not** manufacturing quantities.

If any part is hidden or suppressed, the selected branch or Parts group
shows how many copies have **Both** flags or **Neither**. For example,
suppose two of three copies are hidden and one is suppressed. If a
hidden copy is also suppressed, **Both** and **Neither** each show 1.
If the third copy is suppressed instead, both counts are 0.

Use **Files → Export…** in Structure or 3D to save the complete Parts
list as a new UTF-8 CSV. The export uses the open tab's saved inventory,
not the current search, visibility or selection. Group numbers identify
rows in this Parts list. The CSV includes part filenames without folders,
part and assembly configurations and the assembly's needs-update flag.
Hidden and suppressed counts include flags inherited from parents.
The last two columns, **Hidden and suppressed** and **Neither hidden
nor suppressed**, count the overlap and the copies with neither flag.
A copy without either flag can still be hidden in the 3D view.
Direct BOM exclusions count only flags on the part references themselves.
The counts can overlap; don't subtract them to calculate order quantities.
Labels starting with spreadsheet formula markers are prefixed with an
apostrophe. No linked files are read.

Use **Files → Export saved tree…** for a separate CSV with one row per
occurrence, including subassemblies. **Parent row** points to the exact
containing occurrence; it's blank at the top level. **Saved parts group**
links a part to its Group in the Parts CSV from the same open assembly.
Subassemblies have no part group. Both exports include all copies, even
when folded or filtered. Hidden and Suppressed include inherited flags;
Direct BOM exclusion applies only to that occurrence. These are saved
reference flags, not the current 3D view. Row and group numbers are not
stable identifiers across revisions.

The last two saved tree columns, **Hidden by row** and **Suppressed
by row**, trace each flag separately. A blank means the flag is off.
The occurrence's own row number means it sets the flag directly,
even if a parent also sets it. Otherwise the number identifies the
nearest ancestor that sets it. These numbers refer to the unfiltered
saved tree, not the Parts list.

To find an exported occurrence, enter **#12** in **Tree** for saved
tree row 12. Choose **All** if a status filter hides it. In **Parts**,
**#3** finds saved parts group 3. Use exports from the same open tab:
these numbers are separate from the loaded 3D Components CSV. Only
`#` followed entirely by digits selects a number.

In **Parts**, search by filename, instance or configuration. A match keeps the
whole group's count. Select a part and use **◀** and **▶** to step
through its copies. The path identifies the owning subassembly; hover
to read long names. **Show in tree** reveals that exact occurrence.
For repeated parts, **Find all copies** keeps the selected copy and
searches the tree for its entire saved group, resetting the status to
**All**. You can also type **part#3** in Tree for saved Parts group 3.
Use **Hidden** or **Suppressed** to narrow the results. Parent rows
provide context; **Prev** and **Next** visit only matching copies.
The search does not change 3D visibility or exported quantities.
If a 3D mesh is available, choosing a display state transfers the
selection without forcing a hidden copy to become visible.

The image, if present, is a **static PNG saved by SOLIDWORKS**. Pan and
zoom it like a picture. It may be out of date or show a different display
state. Selecting a row cannot highlight anything in it. Formatlas never
opens referenced files or solves mates. Neither the structure nor the
optional mesh needs a converter.

The reader checks the directory of version-4 block containers against
local member headers and verifies the sizes and CRCs of the members it
reads. The file limit is 128 MiB. Older CFB version 3 assemblies up to
16 MiB can open in **Structure only**, with a static picture if present.
The compound reader uses strict directory parsing and requires a single
ZLB-wrapped component inventory with exact compressed and expanded sizes.
It does not load the legacy 3D display cache.

Some assemblies end the occurrence list with saved color properties.
These are not additional parts. For version 10000, the reader accepts
one such record on the root model when its target identifies exactly
one direct occurrence and its nine numeric fields are valid. These
assemblies open in **Structure only**; the color isn't applied.

Both routes allow up to 4,096 directory entries, 4 MiB of component XML
(4,096 nodes, no DTD) and 8 MiB of PNG data (up to 2,048 × 2,048).
The tree requires one active configuration, unambiguous IDs, consistent
configuration references, explicit flags and no cycles. Expansion stops at 4,096
occurrences and depth 32, counting top-level components at depth zero.

## Saved assembly mesh

When the graphics pass validation and there is only one display state,
the assembly opens in 3D. With multiple states, choose one under **3D mesh**.
Formatlas doesn't guess which state was active. Orbit, section or print
the saved graphics. In assemblies with multiple parts, use **Components**
to select, hide or isolate individual copies. Expand a subassembly to
select its part separately. Clicking the model selects the part.

**Structure** returns to the searchable inventory and picture, with
the same occurrence selected. If the search would hide that occurrence,
Formatlas clears the search. The 3D root has no inventory row.
To find an occurrence in 3D, select it in **Structure** and choose
a saved state under **3D mesh**. Each state lists how many placed
parts it will show out of the whole assembly. With a selection in
Structure, the menu also says whether that copy will be shown or
hidden. For a subassembly it counts the visible parts in that branch.
The row number is from **Tree**, even when selecting a copy in **Parts**.
These counts describe the saved state, not the reference flags or
manual changes in 3D.

A part hidden by that state stays hidden: its row is selected, but
no triangles are highlighted. Use
**Show** to reveal it. Choosing a state while already in 3D resets
visibility and selection, not the camera.

These are saved triangles, not the original solids. They may be stale.
Colors, transparency, annotations and CAD measurements are unavailable.
If the mesh is missing or fails a check, the inventory and image remain
available. Export a self-contained STEP assembly for broader 3D support
and original-geometry measurements.

The first tested layout is a flat, single-configuration version-9000 assembly
with one saved body per part. It requires a configuration not marked for
update, no assembly feature effects and no suppressed, reference-hidden,
virtual or flexible instances. The reader checks the saved instance paths,
part names, configuration IDs, modification stamps, rigid placements
and bounds against the XML. It matches display-state columns by occurrence
ID, not row order. Every occurrence must have graphics, even if a particular
state hides it. Repeated occurrences reuse a model's checked mesh.
Limits: 32 MiB display stream, 1,024 occurrences, 16 states, one million
placed triangles and 1.5 million placed vertices.

A second version-9000 layout holds two different single-body parts
in one all-visible state. The saved assembly box must match the union
of the placed part boxes. Its enclosing sphere is checked against the
two placed part spheres, not the midpoint of the assembly box. Formatlas
also checks the cache stamps, face enclosures, closed surfaces, winding
and packed endpoints. Each part is limited to 1,024 faces and 100,000
triangles. The original part files are not needed.

Selected version-10000 flat assemblies open with **2–10 distinct
single-body parts** and one current, all-visible state. The same per-part
limits apply. Formatlas checks the header and cache stamps, placed boxes,
enclosing sphere, face identifiers and optional per-vertex arrays. It
checks the closed surface of each part before and after placement. For
one three-face corner per part, two copies can differ by up to two
binary32 steps on one axis (at most 1e-15 m) if the edges pair uniquely
and the packed positions agree exactly. This comparison never moves a
vertex. Repeated, virtual and nested components aren't supported by
this layout. No linked part or texture file is opened.

Selected version-11000 flat assemblies can also open in 3D. One layout
requires a single linked, all-visible state in the current configuration.
Its display must contain two or three distinct single-body parts before
any repeated placements. The reader matches the XML and display records
to the model and update stamps, checks face IDs, bounds, edge pairing
and winding, and verifies that the placed meshes retain their endpoints
at display precision. Material records are skipped without opening texture
files. The same overall mesh limits apply, with at most 1,024 faces
and 100,000 triangles per distinct part. Virtual parts still need STEP
for 3D.

One version-11000 layout without a display-state link also opens in 3D:
five distinct single-body parts, one current Default configuration and
one all-visible saved state. Formatlas checks the configuration and
visual records (up to 64 KiB each) against the component IDs, names and
document stamps. It verifies all five placements and checks the shared
face boundaries against the saved triangles. If those checks fail,
you can still browse a valid Structure. This displays the assembly's own
saved mesh, not the current contents of the five part files.

One version-14000 nested layout also opens in 3D. It has six top-level
occurrences, including three subassemblies, with ten placed parts in
total from five single-body models. You can hide or isolate each copy of
a subassembly separately, or select a part within it. Only one current
Default configuration with one all-visible saved state is supported.
Formatlas matches the full chain of occurrence IDs, names and owning
documents to the saved visual state. It checks each composed placement,
the bounds of every group, the body and face records and the shared
edges of adjacent faces. The mesh and per-part limits above apply;
the visual-state stream is limited to 64 KiB. No linked files are needed.

Two flat version-14000 layouts can also open independently: two distinct
single-body parts, or one part followed by two placements of a second
part. Each copy can be selected and hidden separately. These files need
their own complete saved display and one all-visible Default state.
Opening the larger assembly first is neither necessary nor sufficient.

The version-17000 layout is an imported assembly with one embedded
subassembly containing one visible part. Both placements must be identity
transforms. Each assembly must have one current configuration and one
visible state. Formatlas reads the two embedded documents' XML in memory
to cross-check names, configurations, occurrence IDs and modification
stamps. It pairs the separate `FaceTessellations` stream with the display
list by occurrence path, directory keys and ordered face IDs. It checks
bounds, connectivity, edge pairing, positive signed volume and winding.
For edge comparisons only, positions up to 10 nm apart can match. Small
folds in the saved display triangles are preserved, not repaired. Limits:
16 MiB per embedded document, 64 KiB directory, 32 MiB each for the
display and face streams, and 100,000 triangles. Other nested layouts
still need a self-contained STEP export for 3D.

Format reference: the cadmpeg project's
[SOLIDWORKS specification](https://github.com/cadmpeg/cadmpeg/blob/e7b7093d5433c7017b83d9a5e8d9343444edc3b6/docs/formats/sldprt.md),
§§1, 8 and 11 ([CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)).

## Saved part solids

Formatlas opens selected `.sldprt` files read-only. It shows the last
saved solid bodies, not a reconstruction of sketches, feature suppression or
rollback state. It does not reconstruct assemblies or drawings, switch
configurations, run macros or offer CAD measurements on the conversion.
If a file is refused, export STEP from the original application.

For multi-body parts, click a body in the model or use **Components** to
select, hide or isolate it. Body numbers follow the saved geometry order,
not the feature tree. A multi-body part is not an assembly: Formatlas
doesn't open referenced documents or solve mates.

The [offline helper](../README.md#linux-without-nix) uses cadmpeg 0.7.11.
The usual solid reader covers storage versions 14000, 17000 and 19000, with one
configuration and Parasolid format 13006. A supported version alone is
not enough:

- The part must contain 1–64 visible solids. Each must have one closed
  outer shell with consistent orientation. If any body is hidden,
  incomplete or unmeasurable, the whole part is refused.
- Display-list triangles may be omitted from STEP only when the report
  identifies the redundant per-face display records. They are not used
  to reconstruct the solid.
- Open Cascade checks validity, topology and total volume. For multiple
  bodies it also checks each solid in order against the original face
  count, volume (within 0.001%) and tight bounds (within 0.001 mm).
  These are import checks, not a guarantee of surface accuracy.

### Imported version-10000 part with tangent contacts

One additional standalone layout opens as a read-only 3D preview.
It has a single imported feature after the reference planes and origin,
a single Default configuration and a saved local body with 25 planar
and ten cylindrical faces. The example is a BALL-E part. This does
not enable the containing assembly or substitute a standalone revision.

The converter cannot replay the import options and assumes a feature
record length. Formatlas accepts only those specific history diagnostics
after checking the end of the timeline, last body modifier, current body,
local archive and saved visual state. Each stored face key must match
its native attribute even if the converter could match by geometry.
The eight visual face references use a different identifier.

Both the saved strips and converted mesh must match native face trims
and connectivity. At two tangent lines four triangles meet in pairs.
Their normals, face owners and the separate vertex connections at each
end must agree with the original edges. Formatlas does not weld the
contacts. It displays the checked conversion, not the coarser strips.
No native dimensions, appearance reconstruction or external files.

### Symmetric version-10000 and version-11000 parts

Some older parts have two equal principal second moments of volume.
Their individual axes in that plane are undefined, but the saved
geometry and placement don't depend on those directions. Formatlas can
show a checked solid conversion when those two directions are the only
unavailable properties. The decoder can also withhold axes when the
moments are unequal but close relative to its error estimate. That
alone does not qualify a part. Formatlas still requires a single
current Default configuration and matching XML, model and display stamps.

For version 10000 the viewer also verifies the header, file and model
references, and the complete single-state record for
`<Default>_Display State 1`. A short model name may omit the extension
only when the file record has no directory and the configuration names
the same part. Embedded components are unsupported. The isolated
conversion helper checks the original solid, not the viewer's state
selection. A successful helper run alone doesn't establish eligibility.
There is no standalone saved-mesh fallback for this version.

This path requires one visible, closed solid with up to 512 planar and
cylindrical faces. It rejects unknown rollback, suppression, appearance
or geometry diagnostics. Open Cascade checks the converted volume,
body bounds and every trimmed face in order, including surface type,
area and tight bounds. Several hole bottoms can share a plane, but each
face must match separately. Area and volume must agree within 0.001%,
bounds within 0.001 mm. The preview has no native CAD measurements.

### Compound servo gear

The version-10000 servo gear with 40 teeth above the join and eight
below it also opens as a standalone saved solid. Its two equal moments
allow the same two undefined principal directions as above. The
converter cannot compare the bosses to stored profile loops and
assumes a cut when interpreting the third extrusion. Formatlas does
not replay those operations. It checks the original solid for the two
levels, the separate root, tip and flank radii, and the common through
bore. All 292 trimmed faces must pass the conversion checks.

The ten-record state includes both bosses as well as three sketches.
The configuration flags and stamps must agree across the XML and both
configuration records. The three body records link to the extrusions
in construction order. The resolved list instead places the second
boss last, matching the edit times. A stored path is compared as text
only. This check does not need the assembly, approve conflicting
profiles or enable measurements.

### Servo block with four posts

The version-10000 servo block opens independently as a saved solid.
Its nine visual records include three sketches and a cut, not the four
sketches of the BALL-E arm. The cut sketch was edited last. The later
document update must match both headers and the Default content map,
which names the final cut and its body. The appearance record must
match across the visual state, configuration, manager and display cache.
Formatlas does not open a linked assembly or apply a material.

The converter cannot place one curve when comparing the second boss
profile. For the cut it reports internal edges that leave the same
solid and dangling ends that close no region. Only this combination
is supported here. Formatlas checks the saved rectangular block, four
equal posts and three blind holes against the original face bounds,
areas and volume, then checks the transfer of all 20 faces. This is
not a sketch rebuild and does not enable CAD measurements.

### Saved solids with incomplete sketch history

Selected single-state layouts can show the saved solid even when a
sketch, cut or chamfer cannot be replayed. Formatlas never guesses the operation.
It checks the current Default configuration, the saved display records
and their feature references. For version 11000 the main and active
configuration headers must also agree. The display cache must be
present and readable, but its triangles do not define the solid.

Unlike the symmetric cases, these conversions require complete mass
properties. The same solid and individual face checks apply, including
the 0.001 mm bounds limit. If conversion fails, version 11000 can still
show an independently checked saved mesh. Version 10000 cannot.

For version 10000, the verified servo arms have three or four
sketch/extrusion pairs. The eight- and nine-record visual tables must
identify the sketches, origin and three reference planes by ID and
creation stamp. Formatlas checks the feature names and kinds against
the keyword catalog, compares both header logs and matches each pair
to the active configuration's resolved history. A table of the same
length can name a cut in place of a sketch. These checks are specific
to the observed layouts, not a feature rebuild.

The three-sketch arm has 97 faces, including a 20-repeat socket and
six holes along the arm. The four-sketch BALL-E arm has 11 faces.
The version-11000 robot base has 25 faces. Its stored mesh misses the
solid bounds by 0.216 mm. It still fails the mesh check; the converted
solid passes.
The version-11000 robot arm link uses a separate 12-record state. Its
two warnings must concern the edge list and reference face of the same
chamfer. The saved solid has 16 trims on 15 surfaces, including two
cones, two rounded ends and two trims on a shared cylinder. Each trim
is checked independently. The conversion supplies no native dimensions.
Opening a part does not establish that its assembly can open in 3D.

## Older part meshes

For selected version-9000 and version-11000 parts the toolbar says **Experimental saved
mesh · Not a solid**. This view uses the triangles saved by SOLIDWORKS,
which can differ from a newly generated model. It doesn't convert the
part to STEP, infer rollback or suppression, rebuild features or enable
measurements.

The file must have a single current Default configuration. Its XML
creation and modification stamps must match the model record. The
versioned display update stamp must match the modification stamp, and
the storage version must agree with the XML and face layout. These
checks can detect conflicting caches, not prove a rebuild would match.
The offline helper checks for one visible closed solid with plane, cylinder or cone
faces and no unresolved geometry diagnostics. It measures the saved
body independently of the display stream and the mass-property cache.
The mesh must match the face count and bounds (within 0.001 mm), form
one connected surface with opposite triangle edges paired, and agree
with both area and signed volume within 0.1%. This is a display check,
not an accuracy guarantee or a change to solid conversion tolerances.
Each triangle must agree with all three corner normals, both in the
saved coordinates and after packing for display. A triangle that
collapses during packing fails this check.

The helper also measures the tight bounds of each original face.
Each saved face must have a distinct, nonzero key and match exactly
one original face by its six bounds (within 0.000001 mm). Two saved
faces cannot claim the same original. Each strip must stay inside
its own saved box at the precision of the stored positions, ignoring
roundoff within 1e−12 m of coordinate zero. A curved strip need not
reach an extremum between samples. These checks do not prove that
every triangle follows the original trim.
Limits: 64 MiB input, 32 MiB display stream, 512 faces and 100,000 triangles.

## Verification

The NIST MTC Rev-D assembly contains 36 occurrences of eight parts
(1, 1, 1, 1, 4, 4, 10 and 14 copies), two display states and a 640 × 480
image. All 1,131 face tables matched the corresponding standalone parts
byte for byte. Independently placing those part meshes using the XML
reproduced all 617,027 vertices and 436,251 triangles. The two states
show 36 and 10 instances respectively. This verifies saved graphics on
one real assembly, not general solid or assembly support. A separate
nested version-17000 sample had 600 matching face IDs and 6,918 triangles.
An independent reader reproduced the positions, normals and strip indices.
The mesh area and signed volume differed by less than 0.02% from the
embedded body's measured properties. This comparison was a development
check, not a guarantee of solid accuracy.

Of 23 public parts in the [cadmpeg corpus](https://github.com/cadmpeg/cadmpeg/tree/af505c33ac005bf23bf688d176fad7e46dee2107/corpus),
21 passed, including extrusions, cuts, revolutions and curved profiles.
The P01a box measured 20 × 30 × 10 mm (6,000 mm³). In two multi-body
examples a 3,200 mm³ stepped body was accompanied by an 8 × 8 mm boss
ending at 10 or 22 mm. Both matched the original geometry and separate
STEP exports. Two older NIST parts were refused. Separately exported STEP files can
split periodic surfaces differently; compare the source solid rather
than assuming identical face partitioning in another export.

The broader NIST FTC/CTC collection has 11 parts at storage version
11000 (including the two above). All reported an unread rollback state,
ten reported unread configuration suppression and six reported unpaired
shell edges. None qualify for solid conversion. The separate mesh path
accepted CTC-03 (139 faces, 3,368 triangles) and FTC-09 (125 faces,
6,454 triangles). The other nine were refused.

Of the eight standalone MTC version-9000 parts, only the polycarbonate
window passed. Its 1,164 triangles match the assembly's stored window
mesh. The six plane and ten cylinder face bounds matched the saved
solid; the display area and volume differed by less than 0.04%. The
configuration manager's editable fields remain opaque. The other
parts have unresolved geometry, topology or procedural surfaces. A
part appearing in a saved assembly does not qualify its standalone
file for this preview.
