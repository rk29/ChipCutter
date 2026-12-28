@cam
Feature: Extended Facing Passes, Standard Undercut Presets, Bull-Nose Finishing, External Threading, Advisor Fixes, and Reach Checks
  As a CNC Machinist
  I want one-way conventional facing, standard metric T-slot and keyway presets, bull-nose cusp-height finishing, external-boss thread milling, adaptive V-Carve flat clearing, deep-hole and inner-arc advisor fixes, narrow-slot reach detection, rest corner feedrate optimization, and staggered fixture plates to behave accurately
  So that specialized machining setups generate safe, collision-free toolpaths with trustworthy cutting diagnostics

  Scenario: One-way conventional facing cuts every pass in the conventional direction with rapid return moves
    Given a prismatic-block 3D model
    And a 3-axis setup with facing-allowance-box stock
    And a facing operation with a flat-endmill cutter
    And facing pass direction is set to one-way-conventional
    When I generate toolpaths for the setup
    And I run stock simulation
    Then every facing cutting pass travels in the conventional direction with rapid returns between passes
    And setup stock simulation reports zero critical-crashes-or-gouges

  Scenario Outline: Standard metric undercut preset cuts its standardized groove width and depth
    Given a pure-2d setup with deep-rectangular-box stock
    And a slot-undercut operation with a slot-mill cutter
    And the undercut uses the <preset> preset
    And simulation engine is configured to volumetric-3d
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the standard metric undercut toolpath cuts its standardized groove width and depth
    And volumetric stock simulation reports zero critical-crashes-or-gouges

    Examples:
      | preset                 |
      | standard-metric-t-slot |
      | standard-metric-keyway |

  Scenario: 3D parallel finishing with a bull-nose cutter honors cusp-height stepover without gouging the curved surface
    Given a circular-dome 3D model
    And a 3-axis setup with exact-model-box stock
    And a 3d-parallel operation with a bull-nose cutter
    And cusp-height stepover control is enabled on the finishing pass
    And simulation engine is configured to volumetric-3d
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the bull-nose 3D parallel toolpath adapts pass spacing to maintain the target cusp height
    And volumetric stock simulation reports zero critical-crashes-or-gouges

  Scenario: External-boss helical thread milling cuts external helical passes without gouging
    Given a stepped-boss-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a helical-thread-mill operation with a thread-mill cutter
    And thread milling targets an external-boss feature
    And simulation engine is configured to volumetric-3d
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the external-boss thread milling toolpath cuts external helical passes around the boss without gouging
    And volumetric stock simulation reports zero critical-crashes-or-gouges

  Scenario: V-Carve adaptive flat-area clearing clears wide flat interior areas inside the carved outline
    Given a stepped-boss-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a v-carve operation with a v-bit cutter
    And V-Carve flat-area clearing uses adaptive clearing passes
    And simulation engine is configured to volumetric-3d
    When I generate toolpaths for the setup
    And I run stock simulation
    Then the V-Carve operation clears wide flat interior areas using adaptive passes inside the carved outline
    And volumetric stock simulation reports zero critical-crashes-or-gouges

  Scenario: The Machinability Advisor flags deep-bore full-depth finishing, deep-hole chip evacuation, and helical inner-arc overload
    Given a deep-bore-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a helical-bore operation with a flat-endmill cutter
    And the helical bore uses full-depth finishing without inner-arc feed compensation
    And a drilling operation with a twist-drill cutter
    And the deep hole uses non-pecking continuous plunge drilling
    When I run the Machinability Advisor on the setup
    Then the Machinability Advisor flags deep-bore full-depth finish, deep-hole chip evacuation, and helical inner-arc overload hazards

  Scenario: Applying recommended Machinability Advisor fixes clears deep-bore, deep-hole, and inner-arc overload hazards
    Given a deep-bore-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a helical-bore operation with a flat-endmill cutter
    And the helical bore uses full-depth finishing without inner-arc feed compensation
    And a drilling operation with a twist-drill cutter
    And the deep hole uses non-pecking continuous plunge drilling
    And the Machinability Advisor has evaluated the setup
    When I apply the recommended Machinability Advisor fixes
    Then applying the recommended fixes clears deep-bore full-depth finish, deep-hole chip evacuation, and helical inner-arc overload hazards

  Scenario: Tool reach inspection flags narrow-slot blockage for an oversized roughing cutter
    Given a filleted-pocket-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a 2d-pocket operation with a larger-flat-endmill cutter
    And the pocket contains a narrow slot blocked to the roughing cutter
    When I inspect tool reach for the setup
    Then tool reach inspection flags the narrow-slot blockage for the larger cutter

  Scenario: 2D rest finishing pocket slows feedrate through tight corners
    Given a filleted-pocket-plate 3D model
    And a 3-axis setup with exact-model-box stock
    And a 2d-pocket operation with a larger-flat-endmill cutter
    And the pocket contains a narrow slot blocked to the roughing cutter
    And a 2d-pocket operation with a smaller-flat-endmill cutter
    And rest machining and corner feedrate optimization are enabled on the finishing pocket
    When I generate toolpaths for the setup
    Then the rest machining finishing passes reduce feedrate through tight corners

  Scenario: Rest finishing passes stay clear of a staggered modular fixture plate with alternating grid hole kinds
    Given a filleted-pocket-plate 3D model
    And a 3-axis setup with fixture-plate-box stock
    And a staggered modular fixture plate grid is attached to the setup
    And a 2d-pocket operation with a larger-flat-endmill cutter
    And the pocket contains a narrow slot blocked to the roughing cutter
    And a 2d-pocket operation with a smaller-flat-endmill cutter
    And rest machining and corner feedrate optimization are enabled on the finishing pocket
    When I generate toolpaths for the setup
    Then the finishing passes stay above the staggered modular fixture plate and staggered grid hole kinds alternate by row
