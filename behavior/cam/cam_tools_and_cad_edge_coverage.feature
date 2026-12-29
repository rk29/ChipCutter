@cam @tools @cad
Feature: Blind Undercuts, Explicit 3D Deburring, Simultaneous Rotary Spirals, Fixture Rapid Bridging, Avoid Surfaces, Specialty Fusion Import, and Multi-Part Composition
  As a CNC Machinist
  I want blind T-slot entry-bore undercuts, explicit planar-to-cylindrical 3D edge deburring, partial-sector and box-stock simultaneous 4th-axis spirals, automatic rapid bridging over clamps, CAD face avoid zones, aligned fixed-box stock, specialty Fusion 360 cutter import, and mixed solid-and-mesh multi-part setups to behave predictably
  So that complex shop setups generate collision-free toolpaths with trustworthy geometry and tool conversion

  @undercut @simulation
  Scenario: Blind T-slot undercut plunges only through a verified entry bore and splits tall grooves into progressive axial and lateral passes
    Given a pure-2d setup with deep-rectangular-box stock
    And a slot-undercut operation with a slot-mill cutter
    And the slot undercut uses a blind centerline with a verified circular entry bore and multi-pass groove depth
    And simulation engine is configured to volumetric-3d
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the blind T-slot undercut enters and retracts exclusively at the entry bore center
    And the blind T-slot undercut executes multiple axial and lateral passes
    And volumetric stock simulation reports zero critical-crashes-or-gouges

  @undercut
  Scenario Outline: Blind T-slot undercut with <fault> is rejected with a specific undercut error
    Given a pure-2d setup with deep-rectangular-box stock
    And a slot-undercut operation with a slot-mill cutter
    And the blind slot undercut triggers the <fault> rejection fault
    When I attempt to generate toolpaths for the setup
    Then toolpath generation fails with a <fault> blind-slot error

    Examples:
      | fault               |
      | missing-entry-bore  |
      | neck-reach-exceeded |

  @undercut @simulation
  Scenario: Explicit 3D edge deburring traces selected planar-to-cylindrical bore rims and extended open edge chains
    Given a through-hole-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a 3d-edge-deburring operation with a chamfer-mill cutter
    And the 3D edge deburring selects explicit bore rim loops and an open edge chain with lead extensions
    And stock simulation starts from the machined part solid
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the explicit 3D deburring toolpath traces the circular bore rim and extends the open edge chain
    And volumetric stock simulation reports zero critical-crashes-or-gouges

  @rotary @simulation
  Scenario: Simultaneous 4th-axis partial-sector spiral machining honors selected CAD face axial boundaries
    Given a helical-flute-shaft 3D model
    And a 4-axis-rotary setup with cylindrical stock
    And a rotary-4-axis-sim operation with a ball-nose cutter
    And simultaneous 4th-axis spiral machining uses partial-sector coverage
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the simultaneous 4th-axis spiral stays within the selected axial window and angular sector without collisions
    And 4th-axis-rotary stock simulation reports zero collisions

  @rotary @simulation
  Scenario: Simultaneous 4th-axis full-turn spiral roughing clears rectangular rotary stock corners in multiple radial depths
    Given a helical-flute-shaft 3D model
    And a 4-axis-rotary setup with rectangular-box-rotary stock
    And a rotary-4-axis-sim operation with a ball-nose cutter
    And simultaneous 4th-axis spiral machining uses full-turn-box-stock coverage
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the simultaneous 4th-axis spiral clears the rectangular stock corners across at least two radial depth passes over a full rotation
    And 4th-axis-rotary stock simulation reports zero collisions

  @simulation
  Scenario: Automatic rapid fixture routing lifts non-cutting transit moves safely over an intervening toe clamp
    Given a prismatic-block 3D model
    And a 3-axis setup with rectangular-box stock
    And an intervening toe clamp sits across the rapid transit path with automatic rapid fixture avoidance enabled
    And a 2d-pocket operation with a flat-endmill cutter
    And the pocket cuts two separated cavities bridged across the clamp
    And simulation engine is configured to volumetric-3d
    When I generate toolpaths for the setup
    And I run stock simulation
    Then automatic rapid fixture routing lifts transit moves safely above the intervening toe clamp
    And volumetric stock simulation reports zero critical-crashes-or-gouges

  @simulation
  Scenario: CAD face avoid region keeps 3D parallel finishing passes clear of a protected boss surface
    Given a stepped-boss-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a 3d-parallel operation with a ball-nose cutter
    And a CAD face avoid region protects the top surface of the boss
    And simulation engine is configured to volumetric-3d
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the 3D parallel toolpath stays clear of the protected CAD face avoid region
    And volumetric stock simulation reports zero critical-crashes-or-gouges

  @simulation
  Scenario: Fixed-box stock with explicit per-axis alignment and rotated stock placement resolves facing bounds
    Given a prismatic-block 3D model
    And a 3-axis setup with facing-allowance-box stock
    And the setup uses aligned fixed-box stock with a rotated and translated stock placement
    And a facing operation with a flat-endmill cutter
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the facing toolpath covers the resolved aligned fixed-box stock XY envelope
    And setup stock simulation reports zero critical-crashes-or-gouges

  @tools
  Scenario Outline: Importing a Fusion 360 <cutter> specialty tool converts its canonical geometry dimensions
    Given a Fusion 360 specialty library containing a <cutter> tool
    When I import the fusion-360-tool-library
    Then the imported library contains the converted <cutter> geometry with expected millimeter dimensions

    Examples:
      | cutter    |
      | bull-nose |
      | face-mill |
      | lollipop  |
      | slot-mill |
      | dovetail  |
      | engraving |

  @tools
  Scenario: Importing Fusion 360 specialty tools preserves flood and disabled coolant mode presets
    Given a Fusion 360 specialty library with flood and disabled coolant tools
    When I import the fusion-360-tool-library
    Then the imported specialty tools preserve Flood and Disabled default coolant modes

  @tools
  Scenario: Importing a Fusion 360 tool with zero cutting diameter skips the tool and emits a warning
    Given a Fusion 360 library containing a zero-diameter invalid tool
    When I import the fusion-360-tool-library
    Then the Fusion 360 import skips the zero-diameter tool and emits a warning

  @cad @simulation
  Scenario: Multi-part setup combining a positioned STEP solid and a rotated mesh block generates toolpaths across both composed parts
    Given a multi-part setup combining a positioned STEP solid with a through-hole and a rotated triangle mesh block
    And a 3d-parallel operation with a ball-nose cutter
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the composed multi-part setup toolpath spans cutting segments over both the positioned STEP solid and the rotated mesh block
    And setup stock simulation reports zero critical-crashes-or-gouges

  @rotary @simulation
  Scenario: 2-linear-plus-rotary axial-parallel machining honors selected STEP face and edge axial boundaries
    Given a through-hole-plate 3D model
    And a 4-axis-rotary setup with cylindrical stock
    And a rotary-2-linear operation with a ball-nose cutter
    And the rotary-2-linear operation uses axial-parallel partial-sector passes bounded by selected STEP faces and edges
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the axial-parallel rotary toolpath stays within the projected STEP axial U window
    And the axial-parallel rotary toolpath stays within the configured angular sector
    And 4th-axis-rotary stock simulation reports zero collisions

  @rotary @simulation
  Scenario: Relative cylindrical stock oriented along the B rotary axis resolves bounds for rotary machining
    Given a prismatic-block 3D model
    And a 4-axis-rotary setup with cylindrical stock
    And the setup uses Y-axis relative cylindrical stock for B-axis rotary machining
    And a rotary-2-linear operation with a flat-endmill cutter
    And the rotary-2-linear operation uses coarse single-depth spiral passes
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the B-axis rotary toolpath advances along the resolved Y-axis cylindrical stock over a full 360-degree sweep
    And 4th-axis-rotary stock simulation reports zero collisions
