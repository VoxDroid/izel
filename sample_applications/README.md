# Izel Sample Applications (100 Hand-Crafted Programs)

This directory contains **100 individually hand-crafted, domain-authentic Izel applications** (`001` through `100`).
Every program is verified to compile and execute cleanly under `izelc --run` with audited numerical outputs and zero recycled boilerplate templates.

## Run a Single Application

```bash
izelc sample_applications/100_release_health_command_center.iz --run
```

## Verify All 100 Applications

```bash
for f in sample_applications/[0-9][0-9][0-9]_*.iz; do
  echo "Running $f"
  izelc "$f" --run > /dev/null || break
done
```

## Capability Matrix & Learning Guide

- See [`CAPABILITY_MATRIX.md`](./CAPABILITY_MATRIX.md) for a verified feature-to-application mapping.
- See [`TUTORIAL.md`](./TUTORIAL.md) for the recommended domain learning path.

## Application Index

| ID | File | Domain | Description |
| --- | --- | --- | --- |
| 001 | `001_budget_forecast_calculator.iz` | Finance & Budgeting | 12-month household budget forecast with seasonal utility adjustments |
| 002 | `002_mortgage_payment_planner.iz` | Finance & Budgeting | Fixed-rate mortgage amortization tracker using basis points (650 bps = 6.50% APR) |
| 003 | `003_compound_interest_projection.iz` | Finance & Budgeting | Quarterly compound interest projection with recurring quarterly contributions |
| 004 | `004_salary_tax_estimator.iz` | Finance & Budgeting | Progressive 4-tier marginal income tax estimator |
| 005 | `005_subscription_break_even.iz` | Finance & Budgeting | SaaS subscription CAC payback and 12-month cohort margin analyzer |
| 006 | `006_freelance_rate_planner.iz` | Finance & Budgeting | Freelance hourly rate calculator accounting for overhead, tax reserve, and non-billable time |
| 007 | `007_inventory_reorder_calculator.iz` | Finance & Budgeting | Integer square root via Newton-Raphson for Economic Order Quantity (EOQ) |
| 008 | `008_energy_bill_forecast.iz` | Finance & Budgeting | Tiered residential electricity bill forecast (all currency in cents) |
| 009 | `009_fleet_fuel_cost_planner.iz` | Finance & Budgeting | Delivery fleet fuel & idling cost estimator across highway and city routes |
| 010 | `010_trip_budget_optimizer.iz` | Finance & Budgeting | Proof-carrying group trip budget optimizer guaranteeing positive traveler count |
| 011 | `011_sprint_capacity_planner.iz` | Business & Operations | Agile sprint capacity planner accounting for PTO, ceremonies, and focus factor |
| 012 | `012_release_burndown_tracker.iz` | Business & Operations | Release burndown tracker simulating sprint velocity, scope additions, and ETA |
| 013 | `013_customer_churn_monitor.iz` | Business & Operations | 12-month SaaS cohort retention and MRR churn simulator (rates in basis points) |
| 014 | `014_marketing_roi_estimator.iz` | Business & Operations | Multi-channel marketing funnel ROI, CAC, and ROAS estimator |
| 015 | `015_startup_runway_analyzer.iz` | Business & Operations | Startup runway analyzer with monthly revenue growth and planned hiring step-ups |
| 016 | `016_cashflow_guardrail.iz` | Business & Operations | Proof-carrying corporate cashflow guardrail enforcing minimum liquidity covenants |
| 017 | `017_profit_margin_guard.iz` | Business & Operations | Gross margin and promotional discount floor guard (prices in cents) |
| 018 | `018_warehouse_slot_optimizer.iz` | Business & Operations | ABC velocity warehouse slotting optimizer minimizing daily picker travel distance |
| 019 | `019_staffing_shift_planner.iz` | Business & Operations | Three-shift 24/7 staffing planner with relief factor and overtime avoidance |
| 020 | `020_invoice_collection_monitor.iz` | Business & Operations | Accounts receivable aging monitor computing DSO and expected bad-debt reserve |
| 021 | `021_hotel_occupancy_forecaster.iz` | Services, Agri & Energy | 7-day hotel occupancy and dynamic ADR / RevPAR forecaster |
| 022 | `022_restaurant_demand_planner.iz` | Services, Agri & Energy | Bistro lunch & dinner covers, food-cost, and kitchen prep batch planner |
| 023 | `023_clinic_queue_balancer.iz` | Services, Agri & Energy | Urgent-care clinic hourly queue balancer modeling arrivals vs exam-room throughput |
| 024 | `024_school_tuition_planner.iz` | Services, Agri & Energy | 4-year university tuition inflation and monthly savings gap planner |
| 025 | `025_campus_shuttle_scheduler.iz` | Services, Agri & Energy | Campus loop shuttle headway and minimum fleet size scheduler |
| 026 | `026_event_ticket_revenue_model.iz` | Services, Agri & Energy | Tiered live-event ticket revenue and promoter net profit model |
| 027 | `027_farmland_yield_forecast.iz` | Services, Agri & Energy | Farmland crop yield and farm-gate revenue forecaster |
| 028 | `028_irrigation_cycle_planner.iz` | Services, Agri & Energy | 14-day soil moisture balance and automated drip irrigation cycle planner |
| 029 | `029_greenhouse_temperature_model.iz` | Services, Agri & Energy | 24-hour greenhouse thermal control model tracking heating and ventilation hours |
| 030 | `030_solar_output_estimator.iz` | Services, Agri & Energy | Rooftop solar PV array annual generation and utility offset estimator |
| 031 | `031_wind_farm_capacity_planner.iz` | Services, Agri & Energy | Wind farm cubic power-curve output and capacity factor planner (16 x 3.2 MW turbines) |
| 032 | `032_water_usage_guard.iz` | Services, Agri & Energy | Overnight municipal/facility water leak detector analyzing 15-min telemetry intervals |
| 033 | `033_terminal_dashboard_gui.iz` | Ops Dashboards | Terminal system-health dashboard rendering ASCII load gauges inside a scoped zone |
| 034 | `034_logistics_hub_dashboard.iz` | Ops Dashboards | Regional freight logistics hub cross-dock throughput and dock-door utilization dashboard |
| 035 | `035_factory_floor_dashboard.iz` | Ops Dashboards | Manufacturing factory-floor OEE (Availability x Performance x Quality) dashboard |
| 036 | `036_service_desk_dashboard.iz` | Ops Dashboards | IT service desk SLA compliance, weighted backlog, and MTTR dashboard |
| 037 | `037_airport_ops_dashboard.iz` | Ops Dashboards | Airport runway & gate operations dashboard tracking OTP and turnaround efficiency |
| 038 | `038_hospital_ops_dashboard.iz` | Ops Dashboards | Hospital bed-capacity dashboard monitoring ICU, ER, and Med-Surg saturation |
| 039 | `039_data_center_dashboard.iz` | Ops Dashboards | Data center PUE (Power Usage Effectiveness), cooling headroom, and UPS runtime dashboard |
| 040 | `040_city_traffic_dashboard.iz` | Ops Dashboards | Smart-city arterial corridor congestion index and green-wave signal offset dashboard |
| 041 | `041_carbon_emission_tracker.iz` | Systems & ML | Corporate Scope 1/2/3 carbon footprint tracker (kg CO2e and offset budget) |
| 042 | `042_power_grid_stability_model.iz` | Systems & ML | Power grid N-1 contingency and frequency droop stability model (60.000 Hz nominal) |
| 043 | `043_battery_cycle_analyzer.iz` | Systems & ML | Lithium-ion battery pack State-of-Health (SoH) degradation simulator |
| 044 | `044_packet_loss_simulator.iz` | Systems & ML | Deterministic LCG network packet-loss simulator computing retransmissions and goodput |
| 045 | `045_latency_budget_calculator.iz` | Systems & ML | Microservice request-path p99 latency budget calculator against a 150ms SLO |
| 046 | `046_cache_hit_ratio_planner.iz` | Systems & ML | Two-tier L1/L2 cache Effective Access Time (EAT) and origin offload planner |
| 047 | `047_api_throughput_forecast.iz` | Systems & ML | API throughput and Kubernetes horizontal pod autoscaler replica forecaster |
| 048 | `048_query_cost_estimator.iz` | Systems & ML | Relational query planner cost estimator comparing Sequential Scan vs B-Tree Index Scan |
| 049 | `049_search_relevance_tuner.iz` | Systems & ML | Integer BM25-style search relevance scorer comparing three candidate documents |
| 050 | `050_ml_training_budgeter.iz` | Systems & ML | Multi-GPU ML training budgeter computing GPU-hours, checkpoint storage, and spot savings |
| 051 | `051_game_scoreboard_engine.iz` | Games & Simulation | Arcade combo-multiplier scoreboard engine evaluating a 6-wave run |
| 052 | `052_tournament_bracket_planner.iz` | Games & Simulation | Tournament bracket planner computing power-of-two slots, first-round byes, and match counts |
| 053 | `053_loot_drop_balancer.iz` | Games & Simulation | Weighted RPG loot drop balancer with pity-timer escalation over 500 boss kills |
| 054 | `054_quest_reward_calculator.iz` | Games & Simulation | RPG quest reward and quadratic XP level-up progression calculator |
| 055 | `055_racing_lap_predictor.iz` | Games & Simulation | Motorsport stint lap-time predictor modeling fuel burn vs tire degradation cliff |
| 056 | `056_city_builder_economy.iz` | Games & Simulation | City-builder 12-month treasury and population growth simulation |
| 057 | `057_survival_supply_planner.iz` | Games & Simulation | Arctic expedition survival ration & water endurance planner |
| 058 | `058_strategy_resource_model.iz` | Games & Simulation | RTS build-order resource gatherer modeling worker scaling over 180 seconds (10s ticks) |
| 059 | `059_card_deck_probability.iz` | Games & Simulation | Exact hypergeometric opening-hand probability for a 40-card TCG deck |
| 060 | `060_party_damage_simulator.iz` | Games & Simulation | Turn-based RPG 4-hero party vs raid boss combat damage simulator |
| 061 | `061_fraud_signal_monitor.iz` | FinTech & Risk | Real-time card transaction fraud risk scorer (velocity, geo mismatch, device novelty, amount) |
| 062 | `062_credit_risk_scanner.iz` | FinTech & Risk | Consumer credit underwriting scanner evaluating DTI, revolving utilization, and tier |
| 063 | `063_insurance_premium_model.iz` | FinTech & Risk | Actuarial auto insurance annual premium rating model |
| 064 | `064_claim_triage_router.iz` | FinTech & Risk | Insurance claim triage router classifying claims into STP, Standard, or SIU queues |
| 065 | `065_compliance_risk_report.iz` | FinTech & Risk | SOC2 / ISO-27001 control compliance audit readiness scorer |
| 066 | `066_audit_sampling_planner.iz` | FinTech & Risk | Monetary-unit audit sampling planner for financial ledger verification |
| 067 | `067_portfolio_rebalance_assistant.iz` | FinTech & Risk | 60/30/10 Equity/Bond/Cash portfolio drift detector and rebalance trade calculator |
| 068 | `068_retirement_income_projection.iz` | FinTech & Risk | 25-year retirement drawdown projection with inflation-adjusted withdrawals |
| 069 | `069_crypto_volatility_guard.iz` | FinTech & Risk | Proof-carrying crypto volatility guard enforcing max leverage and liquidation distance |
| 070 | `070_forex_position_sizer.iz` | FinTech & Risk | Risk-managed Forex position sizer computing micro-lots from equity, risk %, and stop-loss pips |
| 071 | `071_iot_sensor_health_monitor.iz` | IoT & Telemetry | Industrial IoT sensor fleet health monitor auditing heartbeat age and signal strength |
| 072 | `072_edge_device_battery_guard.iz` | IoT & Telemetry | Low-power LoRaWAN edge device battery lifetime estimator (in microamp-hours) |
| 073 | `073_telemetry_anomaly_score.iz` | IoT & Telemetry | Streaming bearing vibration telemetry anomaly scorer against rolling baseline |
| 074 | `074_factory_maintenance_cycle.iz` | IoT & Telemetry | Factory preventive maintenance cycle tracker across four CNC spindles |
| 075 | `075_predictive_repair_planner.iz` | IoT & Telemetry | Predictive vs reactive maintenance ROI analyzer for a high-throughput bottling line |
| 076 | `076_quality_defect_forecast.iz` | IoT & Telemetry | Electronics SMT manufacturing quality DPMO and First-Pass Yield (FPY) forecaster |
| 077 | `077_sla_breach_early_warning.iz` | IoT & Telemetry | Cloud 99.9% monthly SLA error-budget burn-rate early warning monitor |
| 078 | `078_call_center_staffing_model.iz` | IoT & Telemetry | Contact center staffing model using traffic intensity (Erlangs), occupancy, and shrinkage |
| 079 | `079_shipping_delay_predictor.iz` | IoT & Telemetry | Intermodal freight transit delay predictor factoring port congestion, customs, and storms |
| 080 | `080_last_mile_route_budget.iz` | IoT & Telemetry | Urban last-mile delivery van route budgeter computing cost per delivered parcel (in cents) |
| 081 | `081_learning_progress_tracker.iz` | Learning & Wellness | Curriculum learning progress tracker and completion ETA estimator |
| 082 | `082_exam_readiness_planner.iz` | Learning & Wellness | Certification exam readiness planner across four weighted mock-exam domains |
| 083 | `083_language_practice_scheduler.iz` | Learning & Wellness | Leitner spaced-repetition vocabulary scheduler projecting 14-day review workload |
| 084 | `084_reading_habit_dashboard.iz` | Learning & Wellness | Annual reading habit dashboard computing daily page pace and projected books finished |
| 085 | `085_fitness_training_load.iz` | Learning & Wellness | Endurance athlete Acute:Chronic Workload Ratio (ACWR) injury-risk monitor |
| 086 | `086_calorie_budget_calculator.iz` | Learning & Wellness | Mifflin-St Jeor BMR, TDEE, and daily macro calorie budget calculator |
| 087 | `087_sleep_quality_tracker.iz` | Learning & Wellness | 7-night sleep duration, efficiency, and cumulative sleep debt tracker |
| 088 | `088_hydration_goal_monitor.iz` | Learning & Wellness | Daily hydration goal monitor adjusting for body weight, workout duration, and heat |
| 089 | `089_meditation_streak_keeper.iz` | Learning & Wellness | 14-day meditation habit streak keeper and adherence analyzer |
| 090 | `090_personal_finance_coach.iz` | Learning & Wellness | 50/30/20 personal finance coach checking spending ratios and emergency fund runway |
| 091 | `091_home_renovation_planner.iz` | Home, Civic & Release | Home renovation material estimator (flooring waste, paint coats, labor, contingency) |
| 092 | `092_pet_care_schedule_model.iz` | Home, Civic & Release | Multi-pet care supply & annual preventive budget planner |
| 093 | `093_kitchen_inventory_guard.iz` | Home, Civic & Release | Kitchen par-level inventory guard checking restock quantities across staple items |
| 094 | `094_weekly_meal_budgeter.iz` | Home, Civic & Release | Weekly meal-prep cost calculator comparing batch cooking vs restaurant takeout |
| 095 | `095_small_business_kpi_board.iz` | Home, Civic & Release | Small business weekly KPI board computing basket size, labor ratio, and net profit |
| 096 | `096_nonprofit_donation_forecast.iz` | Home, Civic & Release | Nonprofit annual fundraising forecast with recurring donors and 2:1 corporate matching |
| 097 | `097_volunteer_shift_allocator.iz` | Home, Civic & Release | Community food-bank volunteer shift allocator checking station staffing gaps |
| 098 | `098_community_event_dashboard.iz` | Home, Civic & Release | Neighborhood community street-fair operations and break-even dashboard |
| 099 | `099_disaster_supply_readiness.iz` | Home, Civic & Release | Household 72-hour disaster preparedness audit (water, food, backup power) |
| 100 | `100_release_health_command_center.iz` | Home, Civic & Release | Proof-carrying software release health command center auditing CI, coverage, and self-host parity |
