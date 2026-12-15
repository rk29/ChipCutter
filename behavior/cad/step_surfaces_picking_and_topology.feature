@cad @step @measurement
Feature: STEP Curved Surfaces, Filtered 3D Picking, Selection Expansion, Extended Measurement, Transforms, and Reload Warnings
  As a CNC Machinist
  I want curved and spherical STEP parts, multi-hole plates, and nested assemblies to import cleanly, filtered 3D picking, selection expansion, extended measurements, and axis or mirror transforms to behave accurately, and associative reloads to warn clearly on missing loops or ambiguous faces
  So that complex CAD models can be inspected, oriented, selected, and kept associative across design revisions

  Scenario: Importing STEP parts with freeform curved and spherical surfaces preserves accurate part bounds
    Given STEP model files on disk containing a freeform curved surface and a spherical dome at generated dimensions
    When I import the freeform-curved-step
    And I import the spherical-dome-step
    Then both imported curved STEP models preserve their generated bounding dimensions within geometric tolerance

  Scenario: Importing a STEP planar plate with multiple internal through-holes preserves every hole opening and part bounds
    Given a STEP planar plate file on disk containing multiple internal through-holes at generated positions
    When I import the multi-hole-plate-step
    Then the imported model bounds match the generated dimensions within geometric tolerance
    And every internal through-hole opening on the planar face is preserved cleanly

  Scenario: Importing a nested transformed STEP assembly resolves component placement hierarchy accurately
    Given a nested STEP assembly file on disk with multi-level component placement transforms
    When I import the nested-transformed-step-assembly
    Then the imported model bounds match the generated dimensions within geometric tolerance
    And every nested assembly component resolves to its expected transformed location

  Scenario: Filtering 3D part picking selects faces, edges, edge loops, and cylindrical holes with accurate outward face normals
    Given an imported STEP model containing parallel cylindrical bores with generated diameters and spacing
    When I pick with the faces-only 3D pick filter
    And I pick with the edges-only 3D pick filter
    And I pick with the edge-loops 3D pick filter
    And I pick with the cylindrical-holes-only 3D pick filter
    Then each filtered 3D pick returns the matching geometry kind and an accurate outward face normal

  Scenario: Expanding a 3D selection collects connected open edge chains, coplanar faces, matching-diameter holes, and coaxial bores
    Given an imported STEP model with connected open edges, coplanar faces, matching-diameter holes, and coaxial stepped bores
    When I expand the 3D selection by open-edge-chain
    And I expand the 3D selection by coplanar-faces
    And I expand the 3D selection by matching-diameter-holes
    And I expand the 3D selection by coaxial-bores
    Then each selection expansion collects the exact expected connected features on the part

  Scenario: Measuring vertex-to-vertex, point-to-plane, and coaxial bore alignment reports exact dimensions and a copyable readout
    Given an imported STEP model containing parallel cylindrical bores and stepped coaxial bores with generated dimensions
    When I measure the target CAD geometry with the measurement tool
    Then the measurement tool reports the exact generated vertex-to-vertex-distance within tolerance
    And the measurement tool reports the exact generated point-to-plane-distance within tolerance
    And the measurement tool reports the exact generated coaxial-bore-alignment within tolerance
    And the measurement tool produces a formatted copyable readout matching the measured values

  Scenario: Converting a Y-up CAD model to Z-up and mirroring part geometry updates bounds and outward surface orientation cleanly
    Given a CAD model file saved on disk with generated dimensions
    When I apply the convert-y-up-to-z-up model transform
    And I apply the mirror-across-yz-plane model transform
    Then the transformed model orientation and mirrored bounds match the generated dimensions within geometric tolerance
    And the mirrored model preserves outward-facing surface orientation

  Scenario: Reloading a revised STEP model flags missing edge loops and ambiguous face rematches with clear re-selection warnings
    Given a project referencing an initial STEP model with operations bound to an edge loop and a planar face
    When I reload a revised STEP model with removed-edge-loop
    And I reload a revised STEP model with ambiguous-face-rematch
    Then associative CAD reload flags the missing edge loop and ambiguous face rematch as needing re-selection with clear warnings

  Scenario: Importing a STEP stepped cylinder with a radial cutout window preserves cylindrical bounds and net surface area
    Given a STEP stepped cylinder file on disk containing a radial cutout window at generated dimensions
    When I import the stepped-holed-cylinder-step
    Then the imported model bounds match the generated dimensions within geometric tolerance
    And the stepped cylinder preserves its expected net cylindrical surface area and cutout opening

  Scenario: Importing a high-knot sculpted freeform B-spline STEP solid preserves bounds using bounded adaptive surface division
    Given a high-knot sculpted freeform B-spline STEP file on disk with generated dimensions
    When I import the high-knot-bspline-step
    Then the imported model bounds match the generated dimensions within geometric tolerance
    And the sculpted freeform STEP model preserves its non-planar NURBS surface area

  Scenario: Uniform fit-axis scaling, non-uniform scaling, and mirroring a featured STEP part preserve curved geometry and outward orientation
    Given a featured STEP plate file on disk with cylindrical bores, corner fillets, and generated dimensions
    When I apply uniform fit-axis scaling, non-uniform scaling, and YZ-plane mirroring to the featured STEP model
    Then the uniformly scaled, non-uniformly scaled, and mirrored featured STEP models preserve accurate bounds and outward surface orientation
