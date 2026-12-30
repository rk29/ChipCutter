@simulation
Feature: Pure-STL GPU BVH Rasterization, GPU LRU Checkpoints, B-Axis and Oriented Tri-Dexel Rotary, Multi-Span Undercuts, and Preview Shading
  As a CNC Machinist
  I want pure-STL GPU BVH target rasterization, VRAM-bounded GPU LRU checkpoint restores, B-axis and 45-degree oriented Tri-Dexel rotary simulation, stacked double-T-slot multi-span undercuts, and metallic, error-heatmap, and smooth preview shading across all three stock engines
  So that GPU-accelerated meshes, non-A rotary setups, deep stacked undercuts, and visual stock inspections stay consistent across engines

  Scenario: Pure-STL volumetric 3D stock simulation rasterizes target geometry on the GPU BVH backend
    Given a pure-stl box 3D model with a facing pocket pass
    And simulation engine is configured to volumetric-3d
    And simulation compute backend is configured to gpu
    When I run stock simulation
    Then stock simulation executed on the gpu compute backend at standard resolution
    And stock simulation reports finite remaining-stock volume, removed volume, and surface deviation metrology

  Scenario: Pure-STL top-down 2.5D stock simulation rasterizes target geometry on the GPU BVH backend
    Given a pure-stl box 3D model with a facing pocket pass
    And simulation engine is configured to top-down-25d
    And simulation compute backend is configured to gpu
    When I run stock simulation
    Then stock simulation executed on the gpu compute backend at standard resolution
    And stock simulation reports finite remaining-stock volume, removed volume, and surface deviation metrology

  Scenario: GPU LRU checkpoint cache restores volumetric stock state across repeated timeline scrubs
    Given a GPU volumetric multi-operation simulation timeline
    When I perform the gpu-lru-checkpoint-scrub playback action
    Then GPU LRU checkpoint scrubbing records cache hits and monotonic stock volume restoration

  Scenario: B-axis rotary simulation removes material around the Y rotary axis
    Given a B-axis rotary cylinder project around the Y axis
    And simulation engine is configured to rotary-4-axis
    And simulation compute backend is configured to cpu
    When I run stock simulation
    Then stock simulation reports positive material removal and zero critical errors
    And stock simulation reports finite remaining-stock volume, removed volume, and surface deviation metrology

  Scenario: Oriented 45-degree Tri-Dexel rotary simulation matches CPU and GPU volumetric removal
    Given an oriented 45-degree Tri-Dexel rotary cylinder project
    And simulation engine is configured to volumetric-3d
    And a CPU stock simulation baseline has been recorded for the setup
    And simulation compute backend is configured to gpu
    When I run stock simulation
    Then GPU-accelerated volumetric 3D stock simulation matches standard remaining-stock metrology and collision diagnostics within tolerance
    And stock simulation reports finite remaining-stock volume, removed volume, and surface deviation metrology

  Scenario: Stacked double-T-slot undercuts preserve at least 3 solid vertical spans and 2 internal air cavities
    Given a stacked double-T-slot undercut project simulated in volumetric-3d
    When I cast a vertical caliper ray through the stacked double-T-slot overhang
    Then I expect that probed stock solid span count is >= 3
    And the stacked double-T-slot caliper ray reports at least 2 internal air cavities

  Scenario: GPU volumetric 3D stock simulation detects rapid-into-stock and target-model gouge violations
    Given a GPU volumetric 3D rapid-and-gouge fault project
    And simulation engine is configured to volumetric-3d
    And simulation compute backend is configured to gpu
    When I run stock simulation
    Then stock simulation reports both rapid-into-stock and target-model-gouge critical diagnostics

  Scenario: Oriented 45-degree Tri-Dexel rotary with a relieved-neck cutter detects target gouge and neck interference
    Given an oriented 45-degree Tri-Dexel relieved-neck gouge project
    And simulation engine is configured to volumetric-3d
    And simulation compute backend is configured to cpu
    When I run stock simulation
    Then stock simulation reports oriented rotary target-gouge and relieved-neck diagnostics

  Scenario Outline: Stock preview shading in <shading> mode builds a valid mesh across the <engine> engine
    Given a simulated <engine> stock preview project
    When I generate the <shading> stock preview mesh
    Then the <shading> stock preview mesh has positive triangles and invariant stock volume

    Examples:
      | shading        | engine        |
      | metallic       | top-down-25d  |
      | metallic       | volumetric-3d |
      | metallic       | rotary-4-axis |
      | error-heatmap  | top-down-25d  |
      | error-heatmap  | volumetric-3d |
      | error-heatmap  | rotary-4-axis |
      | smooth-preview | top-down-25d  |
      | smooth-preview | volumetric-3d |
      | smooth-preview | rotary-4-axis |
      | finish-heatmap | top-down-25d  |
