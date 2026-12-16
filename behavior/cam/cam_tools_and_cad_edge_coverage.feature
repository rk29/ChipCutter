@cam @tools @cad
Feature: Blind Undercuts, Explicit 3D Deburring, Simultaneous Rotary Spirals, Fixture Rapid Bridging, Avoid Surfaces, Specialty Fusion Import, and Multi-Part Composition
  As a CNC Machinist
  I want blind T-slot entry-bore undercuts, explicit planar-to-cylindrical 3D edge deburring, partial-sector and box-stock simultaneous 4th-axis spirals, automatic rapid bridging over clamps, CAD face avoid zones, aligned fixed-box stock, specialty Fusion 360 cutter import, and mixed solid-and-mesh multi-part setups to behave accurately
  So that complex shop setups generate collision-free toolpaths with trustworthy geometry and tool conversion

  @undercut @simulation
  Scenario: Blind T-slot undercut plunges only through a verified entry bore and splits tall grooves into progressive axial and lateral passes
    Given a pure-2d setup with deep-rectangular-box stock
    And a slot-undercut operation with a slot-mill cutter
    And the slot undercut uses a blind centerline with a verified circular entry bore and multi-pass groove depth
    When I generate toolpaths for the setup
    And I run volumetric-3d stock simulation
    Then the blind T-slot undercut enters and retracts exclusively at the entry bore center with multiple axial and lateral passes
    And volumetric stock simulation reports zero critical-crashes-or-gouges

  @undercut
  Scenario: Blind T-slot undercut without an entry bore or exceeding cutter neck reach is rejected cleanly
    Given a pure-2d setup with deep-rectangular-box stock
    And a slot-undercut operation with a slot-mill cutter
    And the slot undercut uses a blind centerline without a valid entry bore
    When I attempt to generate toolpaths for the setup
    Then toolpath generation fails with an actionable error

  @undercut @simulation
  Scenario: Explicit 3D edge deburring traces selected planar-to-cylindrical bore rims and extended open edge chains cleanly
    Given a through-hole-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a 3d-edge-deburring operation with a chamfer-mill cutter
    And the 3D edge deburring selects explicit bore rim loops and an open edge chain with lead extensions
    When I generate toolpaths for the setup
    And I run machined-part-volumetric-3d stock simulation
    Then the explicit 3D deburring toolpath traces both the circular bore rim and the extended open edge chain cleanly
    And volumetric stock simulation reports zero critical-crashes-or-gouges

  @rotary @simulation
  Scenario: Simultaneous 4th-axis partial-sector spiral machining honors selected CAD face axial boundaries cleanly
    Given a helical-flute-shaft 3D model
    And a 4-axis-rotary setup with cylindrical stock
    And a rotary-4-axis-sim operation with a ball-nose cutter
    And simultaneous 4th-axis spiral machining uses partial-sector coverage
    When I generate toolpaths for the setup
    And I run 4th-axis-rotary stock simulation
    Then the simultaneous 4th-axis spiral stays within the selected axial window and angular sector without collisions
    And 4th-axis-rotary stock simulation reports zero collisions

  @rotary @simulation
  Scenario: Simultaneous 4th-axis full-turn spiral roughing clears rectangular rotary stock corners in multiple radial depths
    Given a helical-flute-shaft 3D model
    And a 4-axis-rotary setup with rectangular-box-rotary stock
    And a rotary-4-axis-sim operation with a ball-nose cutter
    And simultaneous 4th-axis spiral machining uses full-turn-box-stock coverage
    When I generate toolpaths for the setup
    And I run 4th-axis-rotary stock simulation
    Then the simultaneous 4th-axis spiral clears the rectangular stock corners across multiple radial depth passes cleanly
    And 4th-axis-rotary stock simulation reports zero collisions

  @simulation
  Scenario: Automatic rapid fixture routing lifts non-cutting transit moves safely over an intervening toe clamp
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And an intervening toe clamp sits across the rapid transit path with automatic rapid fixture avoidance enabled
    And a 2d-pocket operation with a flat-endmill cutter
    And the pocket cuts two separated cavities bridged across the clamp
    When I generate toolpaths for the setup
    And I run volumetric-3d stock simulation
    Then automatic rapid fixture routing lifts transit moves safely above the intervening toe clamp
    And volumetric stock simulation reports zero critical-crashes-or-gouges

  @simulation
  Scenario: CAD face avoid region keeps 3D parallel finishing passes clear of a protected boss surface
    Given a stepped-boss-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a 3d-parallel operation with a ball-nose cutter
    And a CAD face avoid region protects the top surface of the boss
    When I generate toolpaths for the setup
    And I run volumetric-3d stock simulation
    Then the 3D parallel toolpath stays clear of the protected CAD face avoid region
    And volumetric stock simulation reports zero critical-crashes-or-gouges

  @simulation
  Scenario: Fixed-box stock with explicit per-axis alignment and rotated stock placement resolves accurate facing bounds
    Given a prismatic-block 3D model
    And a 3-axis setup with facing-allowance-box stock
    And the setup uses aligned fixed-box stock with a rotated and translated stock placement
    And a facing operation with a flat-endmill cutter
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then the facing toolpath covers the resolved aligned fixed-box stock envelope accurately
    And setup stock simulation reports zero critical-crashes-or-gouges

  @tools
  Scenario: Importing a Fusion 360 specialty cutter library converts bull-nose, face-mill, lollipop, slot-mill, dovetail, and engraving cutters accurately
    Given a Fusion 360 specialty cutter library archive with bull-nose, face-mill, lollipop, slot-mill, dovetail, and engraving tools
    When I import the fusion-360-tool-library
    Then every specialty Fusion 360 cutter geometry and coolant preset is converted accurately with warnings for invalid diameters

  @cad @simulation
  Scenario: Multi-part setup combining a positioned STEP solid and a rotated mesh block generates clean toolpaths across both composed parts
    Given a multi-part setup combining a positioned STEP solid with a through-hole and a rotated triangle mesh block
    And a 3d-parallel operation with a ball-nose cutter
    When I generate toolpaths for the setup
    And I run setup stock simulation
    Then the composed multi-part setup toolpath spans both the positioned STEP solid and the rotated mesh block accurately
    And setup stock simulation reports zero critical-crashes-or-gouges

  @rotary @simulation
  Scenario: 2-linear-plus-rotary axial-parallel machining honors selected STEP face and edge axial boundaries cleanly
    Given a through-hole-plate 3D model
    And a 4-axis-rotary setup with cylindrical stock
    And a rotary-2-linear operation with a ball-nose cutter
    And the rotary-2-linear operation uses axial-parallel partial-sector passes bounded by selected STEP faces and edges
    When I generate toolpaths for the setup
    And I run 4th-axis-rotary stock simulation
    Then the axial-parallel rotary toolpath stays within the projected STEP face and edge axial window cleanly
    And 4th-axis-rotary stock simulation reports zero collisions

  @rotary @simulation
  Scenario: Relative cylindrical stock oriented along the B rotary axis resolves accurate bounds for rotary machining
    Given a prismatic-block 3D model
    And a 4-axis-rotary setup with cylindrical stock
    And the setup uses Y-axis relative cylindrical stock for B-axis rotary machining
    And a rotary-2-linear operation with a flat-endmill cutter
    And the rotary-2-linear operation uses coarse single-depth spiral passes
    When I generate toolpaths for the setup
    And I run 4th-axis-rotary stock simulation
    Then the B-axis rotary toolpath spans the resolved Y-axis cylindrical stock cleanly
    And 4th-axis-rotary stock simulation reports zero collisions
